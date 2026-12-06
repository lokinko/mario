use crate::models::analysis::{AnalysisClaim, StructuredAnalysis};
use std::collections::HashSet;
pub const MAX_STRUCTURED_OUTPUT_CHARS: usize = 30_000;
macro_rules! citation_rules {
    () => {
        "user_data仅用授权原值JSON Pointer作sourceRefs，evidenceIds为空；research_evidence只用授权证据ID，sourceRefs为空。原值路径如/facts/summary/monthlySurplus或/facts/holdings/行ID/marketValue。只引非空的字符串、数字或布尔原值，不引对象、数组或空值；只引用当前可用字段，未提供的值不能补零、猜测或用其他金额替代。用户历史原话只能引用/previousTurn/question或/previousTurn/earlierQuestions/从0开始的索引；这些是对话声明，不表示档案已保存修改，用户最新明确更正优先。previousTurn的answer、suggestions、pendingQuestion与memory都是模型或整理文本，禁止作为事实引用。"
    };
}
pub(super) use citation_rules;
pub const STRUCTURED_ANALYSIS_CONTRACT: &str = concat!(
    r#"只返回JSON，不加代码块或说明：
{"answer":"详略得当的综合结论：第一句直接亮明最终判断，随后精炼串联基本面估值、仓位执行与核心风险分歧的裁决逻辑（不逐字复述模块全文），最多1400字","suggestions":[{"action":"本题具体可执行动作或带明确量化/事件门槛的条件触发计划；依赖目标或假设时先写条件再给动作，最多240字","why":"结合规则策略、基本面逻辑与持仓成本/仓位说明理由，比较立即行动与等待的胜率、赔率与交易成本，最多800字","factIndices":[0],"unlessWhen":"推翻本判断或改变动作的具体条件，最多400字，可为空"}],"facts":[{"statement":"引用的输入事实或来源数字","basis":"user_data或research_evidence","sourceRefs":[],"evidenceIds":[]}],"question":null}
suggestions为1–3条，facts为1–8条，factIndices非空、无重复且不越界。严禁把“请你自己查带时间戳报价、翻财报算现金流、核对公告”当成核心建议；严禁反复复读“浮亏不等于低估”“参考价不是实时成交价”“覆盖未知不等于资金缺口”等官僚套话（必要口径提示最多半句带过）。webLeads是网页检索参考线索，禁止写入facts.evidenceIds，但正文分析应充分利用其中查明的公开估值、财报、商品价格与行业背景并注明“据网页线索，待公告复核”。
建议紧扣本题，不凑无关行动或金额；行动句自行包含影响执行金额的口径条件，不能靠why或unlessWhen纠正，也不能与它们矛盾。结余仅另扣尚未包含的付款。新仓位或减仓幅度须解释选择依据及保留风险；依据不足只作非默认算例或给条件公式，不将任意比例作为优先推荐；按目标权重给公式或金额时，行动句先说明卖款留在组合/转出及费用假设，转出须按变化后的总值和现金缺口统一重算。仅在问题需要且资料支持时量化，金额保留精确原值、币种与可复核计算；研究财报或预算未给报告币种时，只沿用原单位并说明币种未提供，不从中文单位、证券代码或用户本位币补成某一币种；建议目标或假设须明确标识并解释，不能冒充facts。无需填满字数。具体法规、监管、保障限额、税率、交易单位等外部数字无本轮来源时不从记忆确定报数。来源的条件、可能性和概念提醒须保留原语气，未核实的现金覆盖只表示资料缺口，不得简称为公司已存在资金不足。
"#,
    "user_data的sourceRefs须非空且每条fact最多12项；不同标的分别组织为独立事实，只选支持该事实必要的原值，facts总数仍为1–8条。",
    citation_rules!(),
    "最多一个追问，不超过200字，否则null。"
);
pub fn parse_structured_analysis_with_aliases(
    content: &str,
    allowed: &HashSet<String>,
    aliases: &crate::context::ContextAliases,
) -> Result<StructuredAnalysis, String> {
    if content.chars().count() > MAX_STRUCTURED_OUTPUT_CHARS {
        return Err(format!(
            "结构化输出超过 {MAX_STRUCTURED_OUTPUT_CHARS} 个字符"
        ));
    }
    let mut rep: StructuredAnalysis =
        serde_json::from_str(extract_json(content)?).map_err(|e| format!("JSON 结构无效：{e}"))?;
    aliases.canonicalize_claims(&mut rep.facts);
    validate_report(&rep, allowed)?;
    Ok(rep)
}
pub fn validate_source_types(
    rep: &StructuredAnalysis,
    ctx: &serde_json::Value,
) -> Result<(), String> {
    validate_claim_sources("facts", &rep.facts, ctx)
}
pub(super) fn validate_claims(
    field: &str,
    claims: &[AnalysisClaim],
    allowed: &HashSet<String>,
    ctx: &serde_json::Value,
) -> Result<(), String> {
    for c in claims {
        validate_claim(c, allowed)?;
    }
    validate_claim_sources(field, claims, ctx)
}
fn validate_claim_sources(
    field: &str,
    claims: &[AnalysisClaim],
    ctx: &serde_json::Value,
) -> Result<(), String> {
    for (i, c) in claims.iter().enumerate() {
        if c.basis != "user_data" && !c.source_refs.is_empty() {
            return Err(format!("{field}[{i}] 的 basis={}，sourceRefs 必须为空；研究事实请仅用本次授权的 evidenceIds 引用", c.basis));
        }
        if c.source_refs.len() > 12 {
            return Err(format!("{field}[{i}].sourceRefs 最多12项，当前{}项；请只保留必要原值，或将不同标的拆分为独立事实（facts 总数仍为1–8条）", c.source_refs.len()));
        }
        let mut seen = HashSet::new();
        for p in &c.source_refs {
            let (grp, fg) = (
                p.split('/').nth(1).unwrap_or_default(),
                p.split('/').nth(2).unwrap_or_default(),
            );
            let hist = p == "/previousTurn/question"
                || p.strip_prefix("/previousTurn/earlierQuestions/")
                    .is_some_and(|x| x.parse::<usize>().is_ok_and(|v| v.to_string() == x));
            let ok = p == "/question"
                || hist
                || (grp == "facts"
                    && matches!(fg, "summary" | "holdings")
                    && p.split('/').count() == if fg == "summary" { 4 } else { 5 });
            if !seen.insert(p) {
                return Err(format!("{field}[{i}] 重复引用：{p}"));
            }
            if !p.starts_with('/') || !ok {
                return Err(format!("个人原始资料引用路径未授权：{p}；只能引用 /question、用户历史原话或 /facts 下 summary、holdings 中的原值"));
            }
            match ctx.pointer(p) {
                None => return Err(format!("个人原始资料引用路径不存在：{p}")),
                Some(serde_json::Value::Object(_) | serde_json::Value::Array(_)) => {
                    return Err(format!(
                        "个人原始资料引用指向对象或数组：{p}；请改引其中的具体原值字段"
                    ))
                }
                Some(serde_json::Value::Null) => {
                    return Err(format!("个人原始资料引用值为空：{p}；只引用当前可用原值"))
                }
                Some(serde_json::Value::String(t)) if t.trim().is_empty() => {
                    return Err(format!("个人原始资料引用值为空：{p}"))
                }
                Some(_) => {}
            }
        }
    }
    Ok(())
}
pub fn render_report(rep: &StructuredAnalysis) -> String {
    let mut parts = vec![
        rep.answer.clone(),
        rep.suggestions
            .iter()
            .map(|s| {
                let p = if s.unless_when.is_empty() {
                    String::new()
                } else {
                    format!("；前提：{}", s.unless_when)
                };
                format!("- {}：{}{p}", s.action, s.why)
            })
            .collect::<Vec<_>>()
            .join("\n"),
    ];
    if let Some(q) = &rep.question {
        parts.push(format!("追问：{q}"));
    }
    parts.join("\n\n")
}
pub(super) fn extract_json(content: &str) -> Result<&str, String> {
    let t = content.trim();
    if !t.starts_with("```") {
        return (t.starts_with('{') && t.ends_with('}'))
            .then_some(t)
            .ok_or_else(|| "输出必须只包含一个 JSON 对象".into());
    }
    let body = t
        .strip_prefix("```json")
        .or_else(|| t.strip_prefix("```JSON"))
        .or_else(|| t.strip_prefix("```"))
        .ok_or("JSON 代码块起始标记无效")?;
    let inner = body
        .strip_suffix("```")
        .ok_or("JSON 代码块缺少结束标记")?
        .trim();
    (inner.starts_with('{') && inner.ends_with('}'))
        .then_some(inner)
        .ok_or_else(|| "代码块中必须只有一个 JSON 对象".into())
}
fn validate_report(rep: &StructuredAnalysis, allowed: &HashSet<String>) -> Result<(), String> {
    check_text("answer", &rep.answer, 1_400)?;
    check_count("facts", rep.facts.len(), 1, 8)?;
    check_count("suggestions", rep.suggestions.len(), 1, 3)?;
    for c in &rep.facts {
        validate_claim(c, allowed)?;
    }
    if let Some(q) = &rep.question {
        check_text("question", q, 200)?;
    }
    for s in &rep.suggestions {
        check_text("suggestions.action", &s.action, 240)?;
        check_text("suggestions.why", &s.why, 800)?;
        if s.unless_when.chars().count() > 400 {
            return Err("suggestions.unlessWhen 不能超过400字符".into());
        }
        check_count("suggestions.factIndices", s.fact_indices.len(), 1, 8)?;
        let mut seen = HashSet::new();
        if s.fact_indices
            .iter()
            .any(|i| *i >= rep.facts.len() || !seen.insert(i))
        {
            return Err("suggestions.factIndices 不能越界或重复".into());
        }
    }
    Ok(())
}
fn validate_claim(c: &AnalysisClaim, allowed: &HashSet<String>) -> Result<(), String> {
    check_text("claim.statement", &c.statement, 1_000)?;
    match c.basis.as_str() {
        "user_data" if !c.evidence_ids.is_empty() => {
            return Err("basis=user_data 时 evidenceIds 必须为空".into())
        }
        "user_data" if c.source_refs.is_empty() => {
            return Err("basis=user_data 时 sourceRefs 必须非空".into())
        }
        "research_evidence" if c.evidence_ids.is_empty() => {
            return Err("basis=research_evidence 时必须提供 evidenceIds".into())
        }
        "user_data" | "research_evidence" => {}
        _ => return Err("claim.basis 只能是 user_data 或 research_evidence".into()),
    }
    let mut seen = HashSet::new();
    for id in &c.evidence_ids {
        if !allowed.contains(id) {
            return Err(format!("引用了本次未授权的证据 ID：{id}"));
        }
        if !seen.insert(id) {
            return Err(format!("同一主张重复引用证据 ID：{id}"));
        }
    }
    Ok(())
}
fn check_count(name: &str, count: usize, min: usize, max: usize) -> Result<(), String> {
    (min..=max)
        .contains(&count)
        .then_some(())
        .ok_or_else(|| format!("{name} 数量必须在 {min}—{max} 之间"))
}
pub(super) fn check_text(name: &str, value: &str, max: usize) -> Result<(), String> {
    match value.trim().chars().count() {
        0 => Err(format!("{name} 不能为空")),
        n if n > max => Err(format!("{name} 不能超过 {max} 个字符")),
        _ => Ok(()),
    }
}
