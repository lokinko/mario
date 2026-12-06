//! Single-pass, stage-aware Markdown rendering for LLM prompts.
use crate::models::{analysis::AnalysisClaim, council::ModuleTrace};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;
const ALIAS_THRESHOLD: usize = 16;
en! { #[derive(Debug, Clone, Copy, PartialEq, Eq)] pub enum RenderStage { Research, Module { has_research_brief: bool }, Synthesizer { has_research_brief: bool }, Direct, } }
st! { #[derive(Debug, Default, Clone)] pub struct ContextAliases { holding_to_alias: HashMap<String, String>, alias_to_holding: HashMap<String, String>, evidence_to_alias: HashMap<String, String>, alias_to_evidence: HashMap<String, String> } }
fn str_of<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).map_or("", str::trim)
}
fn map_str<'a>(m: &'a Map<String, Value>, k: &str) -> &'a str {
    m.get(k).and_then(Value::as_str).map_or("", str::trim)
}
fn arr_of<'a>(m: &'a Map<String, Value>, k: &str) -> &'a [Value] {
    m.get(k)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}
fn obj_of<'a>(m: &'a Map<String, Value>, k: &str) -> Option<&'a Map<String, Value>> {
    m.get(k).and_then(Value::as_object)
}
fn seg(v: &str) -> String {
    v.replace('~', "~0").replace('/', "~1")
}
fn remap_holding(path: &str, map: &HashMap<String, String>) -> Option<String> {
    let (raw, tail) = path.strip_prefix("/facts/holdings/")?.split_once('/')?;
    let key = raw.replace("~1", "/").replace("~0", "~");
    Some(format!("/facts/holdings/{}/{tail}", seg(map.get(&key)?)))
}
fn assign_aliases<'a>(
    ids: impl IntoIterator<Item = &'a str>,
    pfx: char,
    fwd: &mut HashMap<String, String>,
    rev: &mut HashMap<String, String>,
    mut used: HashSet<String>,
) {
    let mut n = rev.len() + 1;
    for id in ids {
        if id.len() <= ALIAS_THRESHOLD || fwd.contains_key(id) {
            continue;
        }
        let alias = loop {
            let c = format!("{pfx}{n}");
            n += 1;
            if used.insert(c.clone()) {
                break c;
            }
        };
        fwd.insert(id.into(), alias.clone());
        rev.insert(alias, id.into());
    }
}
impl ContextAliases {
    pub fn from_payload(payload: &Value) -> Self {
        let mut a = Self::default();
        if let Some(hs) = payload
            .pointer("/facts/holdings")
            .and_then(Value::as_object)
        {
            let used: HashSet<String> = hs.keys().cloned().collect();
            let sorted: BTreeMap<&str, ()> = hs.keys().map(|k| (k.as_str(), ())).collect();
            assign_aliases(
                sorted.into_keys(),
                'h',
                &mut a.holding_to_alias,
                &mut a.alias_to_holding,
                used,
            );
        }
        a.register_evidence_from_payload(payload);
        a
    }
    pub fn register_evidence_from_payload(&mut self, payload: &Value) {
        let ids: Vec<String> = ["researchEvidence", "nativeWebEvidence"]
            .into_iter()
            .filter_map(|k| payload.get(k)?.as_array())
            .flatten()
            .filter_map(|v| v.get("id")?.as_str().map(str::to_owned))
            .collect();
        let used = ids
            .iter()
            .cloned()
            .chain(self.alias_to_evidence.keys().cloned())
            .collect();
        assign_aliases(
            ids.iter().map(String::as_str),
            'e',
            &mut self.evidence_to_alias,
            &mut self.alias_to_evidence,
            used,
        );
    }
    pub fn holding_display<'a>(&'a self, id: &'a str) -> &'a str {
        self.holding_to_alias.get(id).map_or(id, String::as_str)
    }
    pub fn evidence_display<'a>(&'a self, id: &'a str) -> &'a str {
        self.evidence_to_alias.get(id).map_or(id, String::as_str)
    }
    pub fn display_evidence_ids(&self, ids: &[String]) -> Vec<String> {
        ids.iter()
            .map(|id| self.evidence_display(id).into())
            .collect()
    }
    pub fn display_source_ref(&self, path: &str) -> String {
        remap_holding(path, &self.holding_to_alias).unwrap_or_else(|| path.into())
    }
    pub fn canonicalize_claims(&self, claims: &mut [AnalysisClaim]) {
        for c in claims {
            for p in &mut c.source_refs {
                if let Some(r) = remap_holding(p, &self.alias_to_holding) {
                    *p = r;
                }
            }
            for id in &mut c.evidence_ids {
                if let Some(r) = self.alias_to_evidence.get(id.as_str()) {
                    *id = r.clone();
                }
            }
        }
    }
}
fn scalar(v: &Value, trim: bool) -> Option<String> {
    match v {
        Value::String(s) if !s.trim().is_empty() => Some(if trim {
            s.trim().replace(['\r', '\n'], " ")
        } else {
            s.clone()
        }),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}
fn cell(v: &Value) -> Option<String> {
    Some(
        scalar(v, false)?
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('|', "&#124;")
            .replace(['\r', '\n'], "<br>"),
    )
}
fn write_text(out: &mut String, text: &str, allow_fence: bool) {
    if allow_fence && (text.len() > 160 || text.contains(['&', '<', '>', '|', '\n', '\r', '`'])) {
        let f = "`".repeat(
            text.split(|c| c != '`')
                .map(str::len)
                .max()
                .unwrap_or(0)
                .max(2)
                + 1,
        );
        let _ = writeln!(out, "{f}text\n{text}\n{f}");
    } else {
        let _ = writeln!(out, "{text}");
    }
}
fn fmt_refs<'a>(
    srefs: impl IntoIterator<Item = &'a str>,
    eids: impl IntoIterator<Item = &'a str>,
    a: &ContextAliases,
) -> String {
    srefs
        .into_iter()
        .map(|p| a.display_source_ref(p))
        .chain(eids.into_iter().map(|id| a.evidence_display(id).into()))
        .collect::<Vec<_>>()
        .join(", ")
}
pub fn render_for_model(value: &Value) -> String {
    if value
        .as_object()
        .is_some_and(|m| m.contains_key("question") || m.contains_key("facts"))
    {
        render_for_stage(
            value,
            RenderStage::Research,
            &ContextAliases::from_payload(value),
        )
    } else {
        let mut out = String::with_capacity(512);
        render_generic(value, "", &mut out);
        out
    }
}
pub fn render_public_research(pr: &Value) -> String {
    let mut ls = Vec::new();
    let arr_join = |k: &str, f: fn(&Value) -> Option<&str>| -> String {
        pr.get(k)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(f)
            .collect::<Vec<_>>()
            .join(", ")
    };
    for (lbl, val) in [
        ("研究领域", str_of(pr, "domainLabel").into()),
        ("公司", arr_join("companies", |i| i.get("symbol")?.as_str())),
        ("主题", arr_join("topics", Value::as_str)),
        ("检索重点", str_of(pr, "guidance").into()),
    ] {
        if !val.is_empty() {
            ls.push(format!("{lbl}: {val}"));
        }
    }
    ls.join("\n")
}
pub fn render_for_stage(value: &Value, stage: RenderStage, aliases: &ContextAliases) -> String {
    let Some(map) = value.as_object() else {
        let mut out = String::with_capacity(512);
        render_generic(value, "", &mut out);
        return out;
    };
    let mut out = String::with_capacity(4096);
    if let Some(q) = map
        .get("question")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
    {
        out.push_str("\n## 本轮问题（引用：/question）\n");
        write_text(&mut out, q, true);
    }
    if let Some(prev) = obj_of(map, "previousTurn") {
        render_previous(prev, &mut out);
    }
    if let Some(facts) = obj_of(map, "facts") {
        render_facts(facts, aliases, &mut out);
    }
    for (k, hdr) in [
        ("researchEvidence", "研究证据（引用 evidenceIds）"),
        ("nativeWebEvidence", "网页原文证据（引用 evidenceIds）"),
    ] {
        render_evidence(hdr, arr_of(map, k), aliases, &mut out);
    }
    let leads = arr_of(map, "webLeads");
    if !leads.is_empty() {
        out.push_str("\n## 网页检索线索（公开参考线索：正文分析应充分利用并注明“据网页线索，待公告复核”；非一手原文，禁止写入 facts.evidenceIds）\n");
        for l in leads {
            match (str_of(l, "title"), str_of(l, "summary")) {
                ("", "") => {}
                (t, "") | ("", t) => {
                    let _ = writeln!(out, "- {t}");
                }
                (t, s) => {
                    let _ = writeln!(out, "- {t}：{s}");
                }
            }
        }
    }
    if let Some(st) = obj_of(map, "webSearchStatus") {
        let (state, warns) = (map_str(st, "status"), arr_of(st, "warnings"));
        if state != "completed" || !warns.is_empty() {
            let _ = writeln!(out, "\n## 网页检索状态：{state}");
            for w in warns.iter().filter_map(Value::as_str) {
                let _ = writeln!(out, "- {w}");
            }
        }
    }
    let notes = obj_of(map, "memory").map_or(&[][..], |m| arr_of(m, "notes"));
    if !notes.is_empty() {
        out.push_str("\n## 长期记忆（仅参考偏好与背景，禁止引用为事实）\n");
        for n in notes {
            let stmt = str_of(n, "statement");
            if stmt.is_empty() {
                continue;
            }
            let d = n
                .get("date")
                .or_else(|| n.get("updatedAt"))
                .and_then(Value::as_str)
                .and_then(|s| s.get(..10))
                .unwrap_or("");
            let sep = if d.is_empty() { "" } else { "|" };
            let _ = writeln!(
                out,
                "- [{}/{}{sep}{d}] {stmt}",
                str_of(n, "kind"),
                str_of(n, "origin")
            );
        }
    }
    let show_checks = matches!(
        stage,
        RenderStage::Research
            | RenderStage::Direct
            | RenderStage::Module {
                has_research_brief: false
            }
            | RenderStage::Synthesizer {
                has_research_brief: false
            }
    );
    if show_checks {
        if let Some(g) = obj_of(map, "discussionGuide") {
            let cs = arr_of(g, "researchChecks");
            if !cs.is_empty() {
                let tag = match (map_str(g, "domainLabel"), map_str(g, "kind")) {
                    ("", "") => String::new(),
                    (x, "") | ("", x) => format!("（{x}）"),
                    (l, k) => format!("（{l}｜{k}）"),
                };
                let _ = writeln!(out, "\n## 核查清单{tag}");
                for (i, c) in cs.iter().enumerate() {
                    if let Some(t) = c.as_str() {
                        let _ = writeln!(out, "{i}. {t}");
                    }
                }
            }
        }
    }
    if let Some(brief) = obj_of(map, "researchBrief") {
        render_brief(brief, aliases, &mut out);
    }
    const KNOWN: &str = "investmentMethodology,webSearch,question,previousTurn,facts,researchEvidence,nativeWebEvidence,webLeads,webSearchStatus,memory,discussionGuide,researchBrief";
    for (k, v) in map {
        if !KNOWN.split(',').any(|x| x == k) {
            render_generic(v, &format!("/{}", seg(k)), &mut out);
        }
    }
    out
}
fn render_previous(prev: &Map<String, Value>, out: &mut String) {
    let mut ls = Vec::new();
    let q = map_str(prev, "question");
    if !q.is_empty() {
        ls.push(format!("- 上轮提问(/previousTurn/question): {q}"));
    }
    for (i, v) in arr_of(prev, "earlierQuestions").iter().enumerate() {
        if let Some(t) = v.as_str().filter(|s| !s.trim().is_empty()) {
            ls.push(format!(
                "- 更早提问(/previousTurn/earlierQuestions/{i}): {t}"
            ));
        }
    }
    for (k, lbl) in [
        ("answer", "上轮回答(非事实，仅供参考)"),
        ("pendingQuestion", "上轮追问(非事实)"),
    ] {
        let v = map_str(prev, k);
        if !v.is_empty() {
            ls.push(format!("- {lbl}: {v}"));
        }
    }
    let sugs: Vec<&str> = arr_of(prev, "suggestions")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    if !sugs.is_empty() {
        let pos = ls
            .len()
            .saturating_sub(usize::from(!map_str(prev, "pendingQuestion").is_empty()));
        ls.insert(pos, format!("- 上轮建议(非事实): {}", sugs.join("；")));
    }
    if !ls.is_empty() {
        let _ = writeln!(out, "\n## 上一轮对话\n{}", ls.join("\n"));
    }
}
fn render_facts(facts: &Map<String, Value>, aliases: &ContextAliases, out: &mut String) {
    if let Some(sum) = obj_of(facts, "summary") {
        let pairs: Vec<_> = sum
            .iter()
            .filter_map(|(k, v)| scalar(v, true).map(|val| (k, val)))
            .collect();
        if !pairs.is_empty() {
            out.push_str("\n## 个人摘要（引用格式：/facts/summary/{键}）\n");
            for (k, v) in pairs {
                let _ = writeln!(out, "- {}: {v}", seg(k));
            }
        }
    }
    if let Some(hs) = obj_of(facts, "holdings").filter(|m| !m.is_empty()) {
        const FIELDS: &str = "name,symbol,currency,currentQuantity,quantityUnit,contract,costBasis,marketValue,unrealizedProfit,weightPct";
        let cols: Vec<_> = FIELDS
            .split(',')
            .filter(|k| hs.values().any(|v| cell(&v[*k]).is_some()))
            .collect();
        let _ = writeln!(
            out,
            "\n## 当前持仓（引用格式：/facts/holdings/{{行ID}}/{{列名}}）\n| 行ID | {} |\n| --- |{} ",
            cols.join(" | "),
            " --- |".repeat(cols.len())
        );
        if out.ends_with(" \n") {
            out.truncate(out.len() - 2);
            out.push('\n');
        }
        for (id, row) in hs {
            let disp = cell(&Value::String(seg(aliases.holding_display(id)))).unwrap_or_default();
            let _ = write!(out, "| {disp} |");
            for k in &cols {
                let _ = write!(out, " {} |", cell(&row[*k]).unwrap_or_default());
            }
            out.push('\n');
        }
    }
}
fn render_evidence(heading: &str, items: &[Value], aliases: &ContextAliases, out: &mut String) {
    if items.is_empty() {
        return;
    }
    let _ = writeln!(out, "\n## {heading}");
    for obj in items.iter().filter_map(Value::as_object) {
        let (id, title) = (
            aliases.evidence_display(map_str(obj, "id")),
            map_str(obj, "title"),
        );
        let meta: Vec<&str> = "assetName,asOfDate,sourceTier,publisher,stance"
            .split(',')
            .filter_map(|k| {
                let v = map_str(obj, k);
                (!(v.is_empty() || (k == "stance" && v == "neutral"))).then_some(v)
            })
            .collect();
        let hdr = match (title.is_empty(), meta.is_empty()) {
            (false, false) => format!("[{id}] {title}（{}）", meta.join("｜")),
            (false, true) => format!("[{id}] {title}"),
            (true, false) => format!("[{id}] {}", meta.join("｜")),
            (true, true) => format!("[{id}]"),
        };
        let _ = writeln!(out, "\n### {hdr}");
        let notes = map_str(obj, "notes");
        if !notes.is_empty() {
            let _ = writeln!(out, "说明：{notes}");
        }
        if let Some(c) = obj
            .get("claim")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
        {
            write_text(out, c, !c.starts_with("标的: "));
        }
    }
}
fn render_brief(brief: &Map<String, Value>, aliases: &ContextAliases, out: &mut String) {
    out.push_str("\n## 研究简报（线索汇总，引用仍须核对原始资料）\n");
    let fs = arr_of(brief, "findings");
    if !fs.is_empty() {
        out.push_str("### 已核对发现\n");
        for i in fs {
            let strs = |k| {
                i.get(k)
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
            };
            let _ = writeln!(
                out,
                "- [{}|{}] {}",
                str_of(i, "basis"),
                fmt_refs(strs("sourceRefs"), strs("evidenceIds"), aliases),
                str_of(i, "statement")
            );
        }
    }
    for (k, hdr) in [
        ("counterpoints", "### 反方观点"),
        ("unknowns", "### 缺失与未知"),
    ] {
        let arr = arr_of(brief, k);
        if !arr.is_empty() {
            let _ = writeln!(out, "{hdr}");
            for t in arr.iter().filter_map(Value::as_str) {
                let _ = writeln!(out, "- {t}");
            }
        }
    }
    let cs = arr_of(brief, "checks");
    if !cs.is_empty() {
        out.push_str("### 核查项结论\n");
        for c in cs {
            let _ = writeln!(
                out,
                "- #{} [{}] {}",
                c.get("index").and_then(Value::as_u64).unwrap_or(0),
                str_of(c, "status"),
                str_of(c, "note")
            );
        }
    }
}
pub fn render_modules_for_synthesis(modules: &[ModuleTrace], aliases: &ContextAliases) -> String {
    let mut out = String::with_capacity(2048);
    for item in modules {
        let _ = writeln!(out, "\n## 模块 {} · {}", item.id, item.label);
        let Some(a) = item.analysis.as_ref() else {
            let _ = writeln!(
                out,
                "- 状态: 未产出有效结论（{}）",
                item.failure.as_deref().unwrap_or("未执行")
            );
            continue;
        };
        let _ = writeln!(out, "- 立场: {}\n- 摘要: {}", a.stance, a.summary);
        for (lbl, xs) in [
            ("要点", &a.key_points),
            ("触发", &a.triggers),
            ("缺口", &a.data_gaps),
        ] {
            if !xs.is_empty() {
                let _ = writeln!(out, "- {lbl}: {}", xs.join("；"));
            }
        }
        if !a.facts.is_empty() {
            out.push_str("- 引用事实:\n");
            for f in &a.facts {
                let refs = fmt_refs(
                    f.source_refs.iter().map(String::as_str),
                    f.evidence_ids.iter().map(String::as_str),
                    aliases,
                );
                let _ = writeln!(out, "  - [{}|{refs}] {}", f.basis, f.statement);
            }
        }
    }
    out
}
fn render_generic(value: &Value, path: &str, out: &mut String) {
    match value {
        Value::Object(map) => {
            if !path.is_empty() {
                let _ = writeln!(out, "\n## {path}");
            }
            let mut nested = Vec::new();
            for (k, v) in map {
                let child = format!("{path}/{}", seg(k));
                match v {
                    Value::Null => {}
                    Value::Object(_) | Value::Array(_) => nested.push((child, v)),
                    _ => {
                        if let Some(t) = scalar(v, true) {
                            let _ = writeln!(out, "- {child}: {t}");
                        }
                    }
                }
            }
            for (c, v) in nested {
                render_generic(v, &c, out);
            }
        }
        Value::Array(items) if !items.is_empty() => {
            if !path.is_empty() {
                let _ = writeln!(out, "\n## {path}");
            }
            let flat = items
                .iter()
                .all(|i| !matches!(i, Value::Object(_) | Value::Array(_)));
            for (i, v) in items.iter().enumerate() {
                if flat {
                    if let Some(t) = scalar(v, true) {
                        let _ = writeln!(out, "- {path}/{i}: {t}");
                    }
                } else {
                    render_generic(v, &format!("{path}/{i}"), out);
                }
            }
        }
        _ => {
            if let Some(t) = scalar(value, true) {
                let _ = writeln!(out, "- {path}: {t}");
            }
        }
    }
}
