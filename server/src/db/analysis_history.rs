//! AI history and historical web excerpts; never promotes excerpts into user originals.
use crate::models::analysis::{AnalysisHistoryItem, AnalysisResult, StoredAnalysis};
use crate::models::research::ResearchEvidence;
use crate::storage::{params, OptionalRow};
use crate::{db::Database, AppError, AppResult};
use chrono::Utc;
impl Database {
    /// Reuse provider search records from saved answers, without promoting an
    /// assistant's verdict or personal-data inference into a verified fact.
    pub fn automatic_research_evidence(&self) -> AppResult<Vec<ResearchEvidence>> {
        let cutoff = (Utc::now() - chrono::Duration::days(30)).to_rfc3339();
        let traces = self.conn()?.query_all(
            "SELECT trace FROM analyses WHERE created_at >= $1 ORDER BY created_at DESC, id DESC LIMIT 50",
            [cutoff],
            |row| row.get::<_, Option<String>>(0),
        )?;
        let mut seen = std::collections::HashSet::new();
        let mut evidence = Vec::new();
        for trace in traces {
            let Some(trace) = trace.and_then(|text| {
                serde_json::from_str::<crate::models::analysis::AnalysisWorkflowTrace>(&text).ok()
            }) else {
                continue;
            };
            for source in trace.evidence_catalog {
                if !source.id.starts_with("web-")
                    || source.evidence_type != "native_web_excerpt"
                    || source.claim.trim().is_empty()
                    || !chrono::DateTime::parse_from_rfc3339(&source.captured_at)
                        .is_ok_and(|date| date >= Utc::now() - chrono::Duration::days(30))
                    || !reqwest::Url::parse(&source.source_url).is_ok_and(|url| {
                        matches!(url.scheme(), "http" | "https")
                            && url.username().is_empty()
                            && url.password().is_none()
                    })
                    || !seen.insert((source.source_url.clone(), source.claim.clone()))
                {
                    continue;
                }
                evidence.push(ResearchEvidence {
                    id: source.id,
                    asset_name: source.asset_name,
                    category: String::new(),
                    title: source.title,
                    publisher: source.publisher,
                    source_url: source.source_url,
                    source_tier: source.source_tier,
                    evidence_type: source.evidence_type,
                    stance: source.stance,
                    as_of_date: source.as_of_date,
                    claim: source.claim,
                    notes: format!(
                        "mario 自动整理的历史搜索资料；不是当前行情，使用前需核对时效。{}",
                        source.notes
                    ),
                    active: true,
                    captured_at: source.captured_at,
                    attachments: Vec::new(),
                });
                if evidence.len() >= 200 {
                    return Ok(evidence);
                }
            }
        }
        Ok(evidence)
    }
    pub fn save_analysis(&self, result: &AnalysisResult, question: &str) -> AppResult<()> {
        self.conn()?.execute(
            "INSERT INTO analyses (id, question, answer, audit, trace, created_at) VALUES ($1,$2,$3,$4,$5,$6)",
            params![
                result.id,
                question,
                result.answer,
                serde_json::to_string(&result.transparency)?,
                serde_json::to_string(&result.workflow_trace)?,
                result.created_at
            ],
        )?;
        Ok(())
    }
    pub fn analysis_history(&self) -> AppResult<Vec<AnalysisHistoryItem>> {
        let rows = self.conn()?.query_all(
            "SELECT id, question, created_at, audit, CASE WHEN trace IS NOT NULL AND left(ltrim(trace), 1) = '{' THEN jsonb_build_object('version', trace::jsonb->'version', 'verdict', trace::jsonb->'structuredReport'->>'answer')::text ELSE NULL END FROM analyses ORDER BY created_at DESC, id DESC LIMIT 50",
            [],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, Option<String>>(3)?, r.get::<_, Option<String>>(4)?)),
        )?;
        st! { #[derive(serde::Deserialize)] #[serde(rename_all = "camelCase")] struct TraceSummary { version: Option<String>, verdict: Option<String> } }
        Ok(rows
            .into_iter()
            .map(|(id, question, created_at, audit, summary)| {
                let parsed = summary
                    .as_deref()
                    .and_then(|v| serde_json::from_str::<TraceSummary>(v).ok());
                AnalysisHistoryItem {
                    id,
                    question,
                    created_at,
                    transparency: audit.as_deref().and_then(|v| serde_json::from_str(v).ok()),
                    workflow_version: parsed
                        .as_ref()
                        .and_then(|i| i.version.clone())
                        .filter(|v| !v.is_empty()),
                    verdict: parsed.and_then(|i| i.verdict),
                }
            })
            .collect())
    }
    pub fn analysis(&self, id: &str) -> AppResult<StoredAnalysis> {
        reject!(id.trim().is_empty() || id.len() > 128, "分析 ID 无效");
        let row = self
            .conn()?
            .query_row(
                "SELECT id, question, answer, created_at, audit, trace FROM analyses WHERE id=$1",
                [id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, Option<String>>(4)?,
                        row.get::<_, Option<String>>(5)?,
                    ))
                },
            )
            .optional()?
            .ok_or_else(|| AppError::NotFound("找不到这条历史 AI 分析".into()))?;
        Ok(StoredAnalysis {
            id: row.0,
            question: row.1,
            answer: row.2,
            created_at: row.3,
            transparency: row
                .4
                .as_deref()
                .and_then(|value| serde_json::from_str(value).ok()),
            workflow_trace: row
                .5
                .as_deref()
                .and_then(|value| serde_json::from_str(value).ok()),
        })
    }
}
