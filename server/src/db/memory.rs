//! Long-term memory notes and the dreaming watermark, owned by the account schema.
use super::settings::ai::AiSetting;
use crate::models::memory as mm;
use crate::storage::{params, Connection};
use crate::{db::Database, AppError, AppResult};
const DREAM_STATE_KEY: AiSetting = AiSetting::DreamState;
impl Database {
    /// Active notes first, then most recently updated.
    pub fn memory_notes(&self) -> AppResult<Vec<mm::MemoryNote>> {
        read_notes(&*self.conn()?)
    }
    pub fn active_memory_notes(&self) -> AppResult<Vec<mm::MemoryNote>> {
        Ok(self
            .memory_notes()?
            .into_iter()
            .filter(|n| n.active)
            .collect())
    }
    pub fn set_memory_status(&self, id: &str, active: bool) -> AppResult<mm::MemoryNote> {
        let conn = self.conn()?;
        if active {
            let count: i64 = conn.query_row(
                "SELECT COUNT(*) FROM analysis_memories WHERE active=1 AND id<>$1",
                [id],
                |r| r.get(0),
            )?;
            reject!(
                count as usize >= mm::MEMORY_ACTIVE_LIMIT,
                format!(
                    "有效记忆最多 {} 条，请先归档其他记忆",
                    mm::MEMORY_ACTIVE_LIMIT
                )
            );
        }
        conn.execute(
            "UPDATE analysis_memories SET active=$2, updated_at=$3 WHERE id=$1 AND active<>$2",
            params![id, i64::from(active), chrono::Utc::now().to_rfc3339()],
        )?;
        drop(conn);
        self.memory_notes()?
            .into_iter()
            .find(|n| n.id == id)
            .ok_or_else(|| AppError::NotFound("找不到这条记忆".into()))
    }
    pub fn delete_memory(&self, id: &str) -> AppResult<()> {
        reject!(
            self.conn()?
                .execute("DELETE FROM analysis_memories WHERE id=$1", [id])?
                == 0,
            NotFound,
            "找不到这条记忆"
        );
        Ok(())
    }
    pub fn dream_state(&self) -> AppResult<mm::DreamState> {
        read_dream_state(&*self.conn()?)
    }
    /// Completed analyses after the watermark, oldest first, and how many remain in total.
    pub fn undreamed_analyses(&self) -> AppResult<(Vec<mm::DreamSourceAnalysis>, usize)> {
        let conn = self.conn()?;
        let through = read_dream_state(&conn)?.dreamed_through.unwrap_or_default();
        let pending: i64 = conn.query_row(
            "SELECT COUNT(*) FROM analyses WHERE created_at > $1",
            [&through],
            |r| r.get(0),
        )?;
        let analyses = conn.query_all(
            "SELECT id,created_at,question,answer FROM analyses WHERE created_at > $1 ORDER BY created_at, id LIMIT $2",
            params![through, mm::DREAM_BATCH as i64],
            |r| Ok(mm::DreamSourceAnalysis { id: r.get(0)?, created_at: r.get(1)?, question: r.get(2)?, answer: r.get::<_, String>(3)?.chars().take(mm::DREAM_ANSWER_CHARS).collect() }),
        )?;
        Ok((analyses, pending as usize))
    }
    /// Apply screened operations and advance the watermark atomically.
    pub fn apply_dream(
        &self,
        input: &mm::DreamInput,
        ops: &[mm::AcceptedOperation],
        rejected: Vec<String>,
    ) -> AppResult<mm::DreamSummary> {
        let now = chrono::Utc::now().to_rfc3339();
        let mut summary = mm::DreamSummary {
            analyses: input.analyses.len(),
            rejected,
            ..Default::default()
        };
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        for op in ops {
            match op {
                mm::AcceptedOperation::Add {
                    kind,
                    origin,
                    statement,
                    rationale,
                    source_analysis_ids,
                    quote,
                } => {
                    tx.execute(
                        "INSERT INTO analysis_memories(id,kind,origin,statement,rationale,source_analysis_ids,quote,active,created_at,updated_at) VALUES ($1,$2,$3,$4,$5,$6,$7,1,$8,$8)",
                        params![format!("mem-{}", uuid::Uuid::new_v4()), kind.as_str(), origin.as_str(), statement, rationale, serde_json::to_string(source_analysis_ids)?, quote, now],
                    )?;
                    summary.added += 1;
                }
                mm::AcceptedOperation::Update {
                    id,
                    statement,
                    rationale,
                    source_analysis_ids,
                    quote,
                } => {
                    tx.execute(
                        "UPDATE analysis_memories SET statement=$2, rationale=$3, source_analysis_ids=$4, quote=$5, updated_at=$6 WHERE id=$1 AND active=1",
                        params![id, statement, rationale, serde_json::to_string(source_analysis_ids)?, quote, now],
                    )?;
                    summary.updated += 1;
                }
                mm::AcceptedOperation::Archive { id } => {
                    tx.execute("UPDATE analysis_memories SET active=0, updated_at=$2 WHERE id=$1 AND active=1", params![id, now])?;
                    summary.archived += 1;
                }
            }
        }
        let mut state = read_dream_state(&tx)?;
        if let Some(newest) = input.analyses.iter().map(|a| a.created_at.clone()).max() {
            state.dreamed_through = Some(newest);
        }
        (state.last_run_at, state.last_result) = (Some(now), Some(summary.clone()));
        tx.execute("INSERT INTO settings(key,value) VALUES ($1,$2) ON CONFLICT(key) DO UPDATE SET value=excluded.value", params![DREAM_STATE_KEY.key(), serde_json::to_string(&state)?])?;
        validate(&tx)?;
        tx.commit()?;
        Ok(summary)
    }
}
fn read_dream_state(conn: &Connection) -> AppResult<mm::DreamState> {
    Ok(conn
        .query_json_opt(
            "SELECT value FROM settings WHERE key=$1",
            [DREAM_STATE_KEY.key()],
        )?
        .unwrap_or_default())
}
fn read_notes(conn: &Connection) -> AppResult<Vec<mm::MemoryNote>> {
    conn.query_all(
        "SELECT id,kind,origin,statement,rationale,source_analysis_ids,quote,active,created_at,updated_at FROM analysis_memories ORDER BY active DESC, updated_at DESC, id",
        [],
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?, r.get::<_, String>(5)?, r.get::<_, String>(6)?, r.get::<_, i64>(7)?, r.get::<_, String>(8)?, r.get::<_, String>(9)?)),
    )?.into_iter().map(|(id, kind, origin, statement, rationale, sources, quote, active, created_at, updated_at)| {
        let bad = || AppError::Validation(format!("记忆 {id} 的格式无效"));
        Ok(mm::MemoryNote {
            kind: mm::MemoryKind::parse(&kind).ok_or_else(bad)?,
            origin: mm::MemoryOrigin::parse(&origin).ok_or_else(bad)?,
            source_analysis_ids: serde_json::from_str(&sources).map_err(|_| bad())?,
            active: active == 1, id, statement, rationale, quote, created_at, updated_at,
        })
    }).collect()
}
/// Backup imports and dreaming both end here; a malformed note rolls back the transaction.
pub(super) fn validate(conn: &Connection) -> AppResult<()> {
    let notes = read_notes(conn)?;
    let bounded = |v: &str, max: usize| (1..=max).contains(&v.trim().chars().count());
    for n in &notes {
        reject!(
            !bounded(&n.statement, mm::MEMORY_STATEMENT_CHARS)
                || !bounded(&n.rationale, mm::MEMORY_RATIONALE_CHARS)
                || !bounded(&n.quote, mm::MEMORY_QUOTE_CHARS)
                || !(1..=mm::MEMORY_SOURCES_MAX).contains(&n.source_analysis_ids.len())
                || (n.origin == mm::MemoryOrigin::ModelInferred
                    && n.kind != mm::MemoryKind::Viewpoint)
                || [&n.created_at, &n.updated_at]
                    .iter()
                    .any(|v| chrono::DateTime::parse_from_rfc3339(v).is_err()),
            format!("记忆 {} 的内容无效", n.id)
        );
    }
    reject!(
        notes.iter().filter(|n| n.active).count() > mm::MEMORY_ACTIVE_LIMIT,
        format!("有效记忆超过 {} 条上限", mm::MEMORY_ACTIVE_LIMIT)
    );
    read_dream_state(conn)?.validate()
}
