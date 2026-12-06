//! Live evaluation harness (fictional inputs only; invoked by `npm run eval:qa`).
use super::{InvestmentOrchestrator, NativeModelProvider};
use crate::context::{BuiltContext, ContextBuilder, ContextSources};
use crate::models::analysis::{AnalysisRequest, AnalysisResult, AnalysisSettings};
use crate::models::analysis::{ContextSelection, PreviousTurn};
use crate::models::{portfolio::Snapshot, research::ResearchEvidence};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io::{Seek, SeekFrom, Write};
use std::time::Instant;
st! {
    #[derive(Debug, Deserialize)] #[serde(rename_all = "camelCase", deny_unknown_fields)] struct Case { id: String, question: String, focus: String, previous_case_id: Option<String>, scenario: Option<String>, context_selection: Option<ContextSelection>, evidence: Option<Vec<ResearchEvidence>> }
    #[derive(Debug, Serialize)] #[serde(rename_all = "camelCase")] struct CaseResult { id: String, question: String, focus: String, previous_case_id: Option<String>, scenario: Option<String>, status: &'static str, elapsed_ms: u128, request: Option<AnalysisRequest>, context: Option<BuiltContext>, result: Option<AnalysisResult>, error: Option<String> }
}
fn fixtures() -> (Snapshot, Vec<Case>) {
    let mut cases: Vec<Case> =
        serde_json::from_str(include_str!("../../tests/fixtures/qa_eval/questions.json")).unwrap();
    cases.extend(
        serde_json::from_str::<Vec<Case>>(include_str!(
            "../../tests/fixtures/qa_eval/quality.json"
        ))
        .unwrap(),
    );
    (
        serde_json::from_str(include_str!("../../tests/fixtures/qa_eval/snapshot.json")).unwrap(),
        cases,
    )
}
fn select_cases(mut cases: Vec<Case>, filter: Option<&str>) -> Result<Vec<Case>, String> {
    let avail: HashSet<_> = cases.iter().map(|c| c.id.as_str()).collect();
    if avail.len() != cases.len() {
        return Err("duplicate evaluation case ID".into());
    }
    if let Some(f) = filter {
        let ids: Vec<_> = f.split(',').map(str::trim).collect();
        let uniq: HashSet<_> = ids.iter().copied().collect();
        if uniq.len() != ids.len() || ids.iter().any(|id| !avail.contains(id)) {
            return Err("evaluation subset contains empty, duplicate or unknown case IDs".into());
        }
        cases.retain(|c| uniq.contains(c.id.as_str()));
    }
    let mut seen = HashSet::new();
    for c in &cases {
        if let Some(p) = &c.previous_case_id {
            if !seen.contains(p.as_str()) {
                return Err(format!("{} requires earlier selected case {p}", c.id));
            }
        }
        seen.insert(c.id.as_str());
    }
    Ok(cases)
}
fn previous_turn(question: &str, result: &AnalysisResult, earlier: &[String]) -> PreviousTurn {
    let rep = result.workflow_trace.structured_report.as_ref();
    let clip = |s: &str, n| s.chars().take(n).collect();
    let mut hist: Vec<String> = Vec::new();
    for q in earlier.iter().filter(|q| q.as_str() != question) {
        hist.retain(|x| x != q);
        hist.push(clip(q, 300));
    }
    if hist.len() > 5 {
        hist = std::iter::once(hist[0].clone())
            .chain(hist[hist.len() - 4..].iter().cloned())
            .collect();
    }
    PreviousTurn {
        question: clip(question, 200),
        answer: clip(
            rep.map_or(result.answer.as_str(), |r| r.answer.as_str()),
            300,
        ),
        suggestions: rep
            .map(|r| {
                r.suggestions
                    .iter()
                    .take(3)
                    .map(|s| clip(&s.action, 100))
                    .collect()
            })
            .unwrap_or_default(),
        earlier_questions: hist,
        pending_question: rep
            .and_then(|r| r.question.as_deref())
            .map(str::trim)
            .filter(|q| !q.is_empty())
            .map(|q| clip(q, 200)),
    }
}
pub(super) async fn run_live() {
    let env = |k, d: &str| std::env::var(k).unwrap_or_else(|_| d.into());
    let (kind, base) = (
        env("MARIO_EVAL_PROVIDER", "openai-responses")
            .parse()
            .unwrap(),
        env("MARIO_EVAL_BASE_URL", "https://api.openai.com/v1"),
    );
    let (model, key) = (
        std::env::var("MARIO_EVAL_MODEL").expect("MARIO_EVAL_MODEL"),
        std::env::var("MARIO_EVAL_API_KEY").expect("MARIO_EVAL_API_KEY"),
    );
    let provider = NativeModelProvider::new(kind, base, model.clone(), key.clone()).unwrap();
    let (snapshot, all) = fixtures();
    let cases = select_cases(all, std::env::var("MARIO_EVAL_CASES").ok().as_deref()).unwrap();
    let (settings, generated_at) = (AnalysisSettings::default(), chrono::Utc::now().to_rfc3339());
    let mut out = std::fs::File::create(env("MARIO_EVAL_OUT", "qa-eval-report.json")).unwrap();
    let (mut results, mut prev) = (
        Vec::new(),
        HashMap::<String, (String, AnalysisResult, Vec<String>)>::new(),
    );
    for c in &cases {
        let parent = c.previous_case_id.as_ref().and_then(|id| prev.get(id));
        let mut req = AnalysisRequest {
            question: c.question.clone(),
            previous_turn: parent.map(|(q, r, e)| previous_turn(q, r, e)),
            workflow: settings.workflow.clone(),
            web_search: false,
            context_selection: c
                .context_selection
                .clone()
                .unwrap_or_else(|| settings.context_selection.clone()),
            preview_revision: None,
        };
        let evs = c.evidence.clone().unwrap_or_default();
        let ctx = ContextBuilder::build(
            &req,
            &snapshot,
            &ContextSources {
                evidence_candidates: &evs,
                ..Default::default()
            },
        );
        req.preview_revision = Some(ctx.revision.clone());
        let t0 = Instant::now();
        let (status, result, error) =
            match InvestmentOrchestrator::new(&provider).run(&req, &ctx).await {
                Ok(res) => {
                    let mut e = parent.map(|(_, _, p)| p.clone()).unwrap_or_default();
                    if let Some((pq, _, _)) = parent {
                        e.push(pq.clone());
                    }
                    prev.insert(c.id.clone(), (c.question.clone(), res.clone(), e));
                    ("completed", Some(res), None)
                }
                Err(err) => (
                    "failed",
                    None,
                    Some(err.to_string().replace(&key, "[REDACTED]")),
                ),
            };
        results.push(CaseResult {
            id: c.id.clone(),
            question: c.question.clone(),
            focus: c.focus.clone(),
            previous_case_id: c.previous_case_id.clone(),
            scenario: c.scenario.clone(),
            status,
            elapsed_ms: t0.elapsed().as_millis(),
            request: Some(req),
            context: Some(ctx),
            result,
            error,
        });
        let bytes = serde_json::to_vec_pretty(&serde_json::json!({"schemaVersion":1,"generatedAt":generated_at,"model":model,"cases":results})).unwrap();
        out.seek(SeekFrom::Start(0)).unwrap();
        out.write_all(&bytes).unwrap();
        out.set_len(bytes.len() as u64).unwrap();
        out.sync_all().unwrap();
    }
    assert!(results.iter().all(|r| r.status == "completed"));
}
#[test]
fn qa_eval_fixtures_and_followup_budgets_are_valid() {
    let (snapshot, cases) = fixtures();
    for c in select_cases(cases, None).unwrap().iter().take(4) {
        let req = AnalysisRequest {
            question: c.question.clone(),
            workflow: AnalysisSettings::default().workflow,
            web_search: false,
            context_selection: c.context_selection.clone().unwrap_or_default(),
            previous_turn: None,
            preview_revision: None,
        };
        let evs = c.evidence.clone().unwrap_or_default();
        assert!(!ContextBuilder::build(
            &req,
            &snapshot,
            &ContextSources {
                evidence_candidates: &evs,
                ..Default::default()
            }
        )
        .revision
        .is_empty());
    }
    assert!(PreviousTurn {
        question: "问题".into(),
        answer: "😀".repeat(799),
        suggestions: vec![],
        earlier_questions: vec![],
        pending_question: None
    }
    .validate()
    .is_err());
    let _ = previous_turn;
}
