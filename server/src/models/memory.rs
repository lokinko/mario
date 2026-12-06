//! Long-term discussion memory and the dreaming consolidation contract.
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
pub const MEMORY_ACTIVE_LIMIT: usize = 60;
pub const MEMORY_STATEMENT_CHARS: usize = 200;
pub const MEMORY_RATIONALE_CHARS: usize = 300;
pub const MEMORY_QUOTE_CHARS: usize = 200;
pub const MEMORY_SOURCES_MAX: usize = 3;
pub const DREAM_OPERATIONS_MAX: usize = 8;
pub const DREAM_BATCH: usize = 12;
pub const DREAM_DUE_AFTER: usize = 3;
pub const DREAM_ANSWER_CHARS: usize = 1_500;
str_enum! { pub enum MemoryKind { Preference => "preference", Viewpoint => "viewpoint", Context => "context" } }
str_enum! { pub enum MemoryOrigin { UserStated => "userStated", ModelInferred => "modelInferred" } }
dto! {
    #[derive(PartialEq)] pub struct MemoryNote { pub id: String, pub kind: MemoryKind, pub origin: MemoryOrigin, pub statement: String, pub rationale: String, pub source_analysis_ids: Vec<String>, pub quote: String, pub active: bool, pub created_at: String, pub updated_at: String, }
    #[derive(Default, PartialEq)] #[serde(default, deny_unknown_fields)] pub struct DreamState { pub dreamed_through: Option<String>, pub last_run_at: Option<String>, pub last_result: Option<DreamSummary>, }
    #[derive(Default, PartialEq)] #[serde(deny_unknown_fields)] pub struct DreamSummary { pub analyses: usize, pub added: usize, pub updated: usize, pub archived: usize, pub rejected: Vec<String>, }
    pub struct MemoryOverview { pub items: Vec<MemoryNote>, pub dream: DreamState, pub pending_analyses: usize, pub dream_due: bool, pub enabled: bool, }
    pub struct MemoryStatusInput { pub active: bool, }
    #[derive(PartialEq)] pub struct DreamSourceAnalysis { pub id: String, pub created_at: String, pub question: String, pub answer: String, }
    pub struct DreamInput { pub analyses: Vec<DreamSourceAnalysis>, pub memories: Vec<MemoryNote>, }
    #[derive(PartialEq)] #[serde(deny_unknown_fields)] pub struct DreamProposal { pub operations: Vec<DreamOperation>, }
    pub struct DreamOutcome { pub proposal: DreamProposal, pub calls: Vec<crate::models::analysis::ModelCallTrace>, pub validation: crate::models::analysis::OutputValidationTrace, }
}
impl DreamState {
    pub fn validate(&self) -> crate::AppResult<()> {
        for v in [&self.dreamed_through, &self.last_run_at]
            .into_iter()
            .flatten()
        {
            chrono::DateTime::parse_from_rfc3339(v)
                .map_err(|_| crate::AppError::Validation("记忆整理时间格式无效".into()))?;
        }
        Ok(())
    }
}
impl DreamInput {
    pub fn revision(&self) -> String {
        use sha2::{Digest, Sha256};
        format!(
            "{:x}",
            Sha256::digest(serde_json::to_vec(self).unwrap_or_default())
        )
    }
}
en! { #[derive(Debug, Clone, Serialize, Deserialize, PartialEq)] #[serde(tag = "op", rename_all = "camelCase", deny_unknown_fields)] pub enum DreamOperation { #[serde(rename_all = "camelCase")] Add { kind: MemoryKind, origin: MemoryOrigin, statement: String, rationale: String, source_analysis_ids: Vec<String>, quote: String, }, #[serde(rename_all = "camelCase")] Update { id: String, statement: String, rationale: String, source_analysis_ids: Vec<String>, quote: String, }, #[serde(rename_all = "camelCase")] Archive { id: String, reason: String }, } }
en! { #[derive(Debug, Clone, PartialEq)] pub enum AcceptedOperation { Add { kind: MemoryKind, origin: MemoryOrigin, statement: String, rationale: String, source_analysis_ids: Vec<String>, quote: String, }, Update { id: String, statement: String, rationale: String, source_analysis_ids: Vec<String>, quote: String, }, Archive { id: String, }, } }
pub fn screen_operations(
    input: &DreamInput,
    proposal: &DreamProposal,
) -> (Vec<AcceptedOperation>, Vec<String>) {
    let (mut accepted, mut rejected, mut touched) = (Vec::new(), Vec::new(), HashSet::new());
    let mut statements: HashSet<_> = input
        .memories
        .iter()
        .filter(|n| n.active)
        .map(|n| normalize(&n.statement))
        .collect();
    let mut active = input.memories.iter().filter(|n| n.active).count();
    for (i, op) in proposal.operations.iter().enumerate() {
        let label = format!("操作{}", i + 1);
        if i >= DREAM_OPERATIONS_MAX {
            rejected.push(format!("{label}：单次整理最多 {DREAM_OPERATIONS_MAX} 项"));
            continue;
        }
        let checked = match op {
            DreamOperation::Add {
                kind,
                origin,
                statement,
                rationale,
                source_analysis_ids,
                quote,
            } => check_note(
                input,
                *origin,
                statement,
                rationale,
                source_analysis_ids,
                quote,
            )
            .and_then(|()| {
                if *origin == MemoryOrigin::ModelInferred && *kind != MemoryKind::Viewpoint {
                    return Err("偏好与背景只能来自用户原话，不能由模型推断".into());
                }
                if !statements.insert(normalize(statement)) {
                    return Err("与已有记忆重复".into());
                }
                if active >= MEMORY_ACTIVE_LIMIT {
                    return Err(format!("有效记忆已达 {MEMORY_ACTIVE_LIMIT} 条上限"));
                }
                active += 1;
                Ok(AcceptedOperation::Add {
                    kind: *kind,
                    origin: *origin,
                    statement: statement.trim().into(),
                    rationale: rationale.trim().into(),
                    source_analysis_ids: source_analysis_ids.clone(),
                    quote: quote.trim().into(),
                })
            }),
            DreamOperation::Update {
                id,
                statement,
                rationale,
                source_analysis_ids,
                quote,
            } => existing(input, id, &mut touched).and_then(|note| {
                check_note(
                    input,
                    note.origin,
                    statement,
                    rationale,
                    source_analysis_ids,
                    quote,
                )?;
                if normalize(statement) != normalize(&note.statement)
                    && !statements.insert(normalize(statement))
                {
                    return Err("与已有记忆重复".into());
                }
                Ok(AcceptedOperation::Update {
                    id: id.clone(),
                    statement: statement.trim().into(),
                    rationale: rationale.trim().into(),
                    source_analysis_ids: source_analysis_ids.clone(),
                    quote: quote.trim().into(),
                })
            }),
            DreamOperation::Archive { id, reason } => {
                existing(input, id, &mut touched).and_then(|_| {
                    let len = reason.trim().chars().count();
                    if len == 0 || len > MEMORY_RATIONALE_CHARS {
                        return Err(format!(
                            "归档理由须非空且不超过 {MEMORY_RATIONALE_CHARS} 字"
                        ));
                    }
                    active = active.saturating_sub(1);
                    Ok(AcceptedOperation::Archive { id: id.clone() })
                })
            }
        };
        match checked {
            Ok(op) => accepted.push(op),
            Err(r) => rejected.push(format!("{label}：{r}")),
        }
    }
    (accepted, rejected)
}
fn existing<'a>(
    input: &'a DreamInput,
    id: &str,
    touched: &mut HashSet<String>,
) -> Result<&'a MemoryNote, String> {
    let note = input
        .memories
        .iter()
        .find(|n| n.id == id && n.active)
        .ok_or_else(|| format!("记忆 {id} 不存在或已归档"))?;
    if !touched.insert(id.to_owned()) {
        return Err(format!("同一次整理重复修改记忆 {id}"));
    }
    Ok(note)
}
fn check_note(
    input: &DreamInput,
    origin: MemoryOrigin,
    statement: &str,
    rationale: &str,
    sources: &[String],
    quote: &str,
) -> Result<(), String> {
    for (name, val, max) in [
        ("statement", statement, MEMORY_STATEMENT_CHARS),
        ("rationale", rationale, MEMORY_RATIONALE_CHARS),
        ("quote", quote, MEMORY_QUOTE_CHARS),
    ] {
        let len = val.trim().chars().count();
        if len == 0 || len > max {
            return Err(format!("{name} 须为 1–{max} 字"));
        }
    }
    if sources.is_empty() || sources.len() > MEMORY_SOURCES_MAX {
        return Err(format!("须引用 1–{MEMORY_SOURCES_MAX} 条本次分析"));
    }
    let mut cited = Vec::new();
    for id in sources {
        let a = input
            .analyses
            .iter()
            .find(|a| &a.id == id)
            .ok_or_else(|| format!("引用了本次未提供的分析 {id}"))?;
        if cited.iter().any(|s: &&DreamSourceAnalysis| s.id == *id) {
            return Err(format!("重复引用分析 {id}"));
        }
        cited.push(a);
    }
    let q = quote.trim();
    let found = cited.iter().any(|a| match origin {
        MemoryOrigin::UserStated => a.question.contains(q),
        MemoryOrigin::ModelInferred => a.question.contains(q) || a.answer.contains(q),
    });
    if !found {
        return Err(match origin {
            MemoryOrigin::UserStated => "quote 不是所引分析中用户问题的原文".into(),
            MemoryOrigin::ModelInferred => "quote 不是所引分析问题或回答的原文".into(),
        });
    }
    Ok(())
}
fn normalize(v: &str) -> String {
    v.chars()
        .filter(|c| {
            !c.is_whitespace() && !c.is_ascii_punctuation() && !"，。；：、！？".contains(*c)
        })
        .collect::<String>()
        .to_lowercase()
}
