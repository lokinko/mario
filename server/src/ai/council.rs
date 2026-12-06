//! Machine contracts and parsers for the research agent and specialist modules.
use super::structured_output::MAX_STRUCTURED_OUTPUT_CHARS;
use super::structured_output::{check_text, citation_rules, extract_json, validate_claims};
use crate::models::council::{ModuleAnalysis, ResearchBrief, MODULE_FACTS_MAX, MODULE_GAP_CHARS};
use crate::models::council::{MODULE_ITEM_CHARS, MODULE_STANCE_CHARS, MODULE_SUMMARY_CHARS};
use crate::models::council::{RESEARCH_FINDINGS_MAX, RESEARCH_NOTES_MAX, RESEARCH_NOTE_CHARS};
use std::collections::HashSet;
pub const RESEARCH_BRIEF_CONTRACT: &str = concat!(
    r#"只返回JSON，不加代码块或说明：
{"findings":[{"statement":"与本题直接相关的输入事实或来源要点","basis":"user_data或research_evidence","sourceRefs":[],"evidenceIds":[]}],"counterpoints":["与用户倾向或常见结论相反、且有资料支撑或值得核查的观点，最多300字"],"unknowns":["影响判断但本轮资料缺失的信息，最多300字"],"checks":[{"index":0,"status":"covered或not_applicable或missing_source","note":"该核查项的结论依据或缺口，最多300字"}]}
"#,
    "findings为0–10条，user_data的sourceRefs须非空且每条最多12项。",
    citation_rules!(),
    r#"counterpoints与unknowns各0–6条。checks对discussionGuide.researchChecks的每一项恰好给一条，index从0开始：授权资料已直接回答该项才写covered；资料缺失写missing_source；与本题无关写not_applicable。不写建议、结论或行动。webLeads是公开检索线索，禁止写入findings.evidenceIds，但可将其中的关键行业/财报/估值线索提炼进counterpoints或unknowns并注明“据网页线索，待公告复核”。"#
);

pub const MODULE_ANALYSIS_CONTRACT: &str = concat!(
    r#"只返回JSON，不加代码块或说明：
{"stance":"本模块的一句话核心立场与判断，最多120字","summary":"本模块的高密度专业分析，直接给逻辑、盈利/估值/仓位/风险拆解，严禁官僚套话和把查财报踢回给用户，最多600字","keyPoints":["支撑本模块判断的核心论点，1–4条，每条最多240字"],"triggers":["明确的可执行触发条件、边界条件或证伪锚，1–3条，每条最多240字"],"dataGaps":["真正卡住决策的1–3个关键信息缺口，可为空数组，每条最多180字"],"facts":[{"statement":"引用的授权事实","basis":"user_data或research_evidence","sourceRefs":[],"evidenceIds":[]}]}
"#,
    "facts为0–5条（有授权资料支撑时尽量列出关键事实），user_data的sourceRefs须非空且每条最多12项；webLeads可写入summary/keyPoints并注明“据网页线索，待公告复核”，但严禁写入facts.evidenceIds。",
    citation_rules!()
);
pub fn parse_research_brief_with_aliases(
    content: &str,
    allowed: &HashSet<String>,
    ctx: &serde_json::Value,
    aliases: &crate::context::ContextAliases,
) -> Result<ResearchBrief, String> {
    if content.chars().count() > MAX_STRUCTURED_OUTPUT_CHARS {
        return Err(format!("研究简报超过 {MAX_STRUCTURED_OUTPUT_CHARS} 个字符"));
    }
    let mut b: ResearchBrief =
        serde_json::from_str(extract_json(content)?).map_err(|e| format!("JSON 结构无效：{e}"))?;
    if b.findings.len() > RESEARCH_FINDINGS_MAX {
        return Err(format!("findings 最多 {RESEARCH_FINDINGS_MAX} 条"));
    }
    aliases.canonicalize_claims(&mut b.findings);
    validate_claims("findings", &b.findings, allowed, ctx)?;
    for (f, xs) in [
        ("counterpoints", &b.counterpoints),
        ("unknowns", &b.unknowns),
    ] {
        if xs.len() > RESEARCH_NOTES_MAX {
            return Err(format!("{f} 最多 {RESEARCH_NOTES_MAX} 条"));
        }
        for n in xs {
            check_text(f, n, RESEARCH_NOTE_CHARS)?;
        }
    }
    let expected = ctx["discussionGuide"]["researchChecks"]
        .as_array()
        .map_or(0, Vec::len);
    let mut idx: Vec<_> = b.checks.iter().map(|c| c.index).collect();
    idx.sort_unstable();
    if idx != (0..expected).collect::<Vec<_>>() {
        return Err(format!(
            "checks 必须对 researchChecks 的 {expected} 项各给一条，index 从0开始且不重复"
        ));
    }
    for c in &b.checks {
        check_text("checks.note", &c.note, RESEARCH_NOTE_CHARS)?;
    }
    Ok(b)
}
pub fn parse_module_analysis_with_aliases(
    content: &str,
    allowed: &HashSet<String>,
    ctx: &serde_json::Value,
    aliases: &crate::context::ContextAliases,
) -> Result<ModuleAnalysis, String> {
    if content.chars().count() > MAX_STRUCTURED_OUTPUT_CHARS {
        return Err(format!("模块分析超过 {MAX_STRUCTURED_OUTPUT_CHARS} 个字符"));
    }
    let mut a: ModuleAnalysis =
        serde_json::from_str(extract_json(content)?).map_err(|e| format!("JSON 结构无效：{e}"))?;
    check_text("stance", &a.stance, MODULE_STANCE_CHARS)?;
    check_text("summary", &a.summary, MODULE_SUMMARY_CHARS)?;
    if !(1..=4).contains(&a.key_points.len()) {
        return Err("keyPoints 数量必须在 1—4 之间".into());
    }
    for p in &a.key_points {
        check_text("keyPoints", p, MODULE_ITEM_CHARS)?;
    }
    if !(1..=3).contains(&a.triggers.len()) {
        return Err("triggers 数量必须在 1—3 之间".into());
    }
    for t in &a.triggers {
        check_text("triggers", t, MODULE_ITEM_CHARS)?;
    }
    if a.data_gaps.len() > 3 {
        return Err("dataGaps 最多 3 条".into());
    }
    for g in &a.data_gaps {
        check_text("dataGaps", g, MODULE_GAP_CHARS)?;
    }
    if a.facts.len() > MODULE_FACTS_MAX {
        return Err(format!("facts 最多 {MODULE_FACTS_MAX} 条"));
    }
    aliases.canonicalize_claims(&mut a.facts);
    validate_claims("facts", &a.facts, allowed, ctx)?;
    Ok(a)
}
