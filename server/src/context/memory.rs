//! Choose which long-term memory notes enter one analysis.
use crate::models::analysis::AnalysisRequest;
use crate::models::memory::{MemoryKind, MemoryNote, MemoryOrigin};
use serde_json::{json, Value};
use std::collections::HashSet;
const PREFERENCES_MAX: usize = 4;
const NOTES_MAX: usize = 10;
pub fn select<'a>(request: &AnalysisRequest, notes: &'a [MemoryNote]) -> Vec<&'a MemoryNote> {
    let sel = &request.context_selection;
    if !sel.include_memory {
        return Vec::new();
    }
    let mut active: Vec<_> = notes.iter().filter(|n| n.active).collect();
    active.sort_by(|a, b| b.updated_at.cmp(&a.updated_at).then(a.id.cmp(&b.id)));
    let mut chosen: Vec<_> = active
        .iter()
        .filter(|n| n.kind == MemoryKind::Preference && n.origin == MemoryOrigin::UserStated)
        .take(PREFERENCES_MAX)
        .copied()
        .collect();
    if !sel.all_financial_groups() {
        return chosen;
    }
    let mut text = request.question.clone();
    if let Some(t) = &request.previous_turn {
        text.push('\n');
        text.push_str(&t.question);
        for q in &t.earlier_questions {
            text.push('\n');
            text.push_str(q);
        }
    }
    let query = bigrams(&text);
    let mut relevant: Vec<_> = active
        .iter()
        .filter(|n| !chosen.iter().any(|c| c.id == n.id))
        .filter_map(|n| {
            let k = bigrams(&n.statement).intersection(&query).count();
            (k > 0).then_some((k, *n))
        })
        .collect();
    relevant.sort_by(|a, b| b.0.cmp(&a.0));
    chosen.extend(
        relevant
            .into_iter()
            .take(NOTES_MAX - chosen.len())
            .map(|(_, n)| n),
    );
    chosen
}
pub fn payload(notes: &[&MemoryNote]) -> Value {
    json!({
        "notes": notes.iter().map(|n| {
            let mut m = serde_json::Map::new();
            m.insert("kind".into(), json!(n.kind));
            m.insert("origin".into(), json!(n.origin));
            m.insert("statement".into(), json!(n.statement));
            if let Some(d) = n.updated_at.get(..10).filter(|d| !d.trim().is_empty()) {
                m.insert("date".into(), json!(d));
            }
            Value::Object(m)
        }).collect::<Vec<_>>()
    })
}
fn bigrams(text: &str) -> HashSet<(char, char)> {
    let chars: Vec<_> = text
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect();
    chars.windows(2).map(|w| (w[0], w[1])).collect()
}
