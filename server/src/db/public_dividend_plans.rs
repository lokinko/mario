//! Public forecast cache only. Account scopes and implemented-dividend storage stay separate.
use crate::storage::{params, ManagedConn, OptionalRow};
use crate::{models::market::dividend_plans::PlanSnapshot, AppResult};
use std::collections::{BTreeMap, HashMap};
use std::sync::{atomic::AtomicUsize, RwLock};
use std::time::{Duration, Instant};
const CACHE_TTL: Duration = Duration::from_secs(30);
st! { pub(crate) struct PublicDividendPlans { db: ManagedConn, cache: RwLock<HashMap<String, (PlanSnapshot, Instant)>>, query_count: AtomicUsize } }
impl PublicDividendPlans {
    pub fn postgres(url: &str) -> AppResult<Self> {
        Self::open(url, "mario_market")
    }
    fn open(url: &str, schema: &str) -> AppResult<Self> {
        Ok(Self {
            db: ManagedConn::open(
                url,
                schema,
                "SELECT pg_advisory_xact_lock(hashtextextended(current_schema(),0)); CREATE TABLE IF NOT EXISTS dividend_plan_snapshots (symbol TEXT PRIMARY KEY, payload TEXT NOT NULL);",
            )?,
            cache: RwLock::new(HashMap::new()),
            query_count: AtomicUsize::new(0),
        })
    }
    #[cfg(test)]
    pub(crate) fn test() -> Self {
        Self::open(
            &std::env::var("MARIO_TEST_DATABASE_URL").unwrap(),
            &format!("plan_test_{}", uuid::Uuid::new_v4().simple()),
        )
        .unwrap()
    }
    #[cfg(test)]
    pub(crate) fn query_count(&self) -> usize {
        self.query_count.load(std::sync::atomic::Ordering::Relaxed)
    }
    pub fn calendar_snapshot(&self, symbol: &str) -> AppResult<PlanSnapshot> {
        if let Some((cached, at)) = self
            .cache
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(symbol)
        {
            if at.elapsed() < CACHE_TTL {
                return Ok(cached.clone());
            }
        }
        self.query_count
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let payload: Option<String> = self.db.read(|c| {
            c.query_row(
                "SELECT payload FROM dividend_plan_snapshots WHERE symbol=$1",
                [symbol],
                |r| r.get(0),
            )
            .optional()
        })?;
        let snapshot: PlanSnapshot = payload
            .as_deref()
            .map(serde_json::from_str)
            .transpose()?
            .unwrap_or_default();
        self.cache
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(symbol.to_owned(), (snapshot.clone(), Instant::now()));
        Ok(snapshot)
    }
    pub fn calendar_snapshots(
        &self,
        symbols: &[String],
    ) -> AppResult<BTreeMap<String, PlanSnapshot>> {
        if symbols.is_empty() {
            return Ok(BTreeMap::new());
        }
        let mut results = BTreeMap::new();
        let mut missing = Vec::new();
        {
            let cache = self
                .cache
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            for symbol in symbols {
                if results.contains_key(symbol) {
                    continue;
                }
                if let Some((cached, at)) = cache.get(symbol) {
                    if at.elapsed() < CACHE_TTL {
                        results.insert(symbol.clone(), cached.clone());
                        continue;
                    }
                }
                missing.push(symbol.clone());
            }
        }
        missing.sort();
        missing.dedup();
        if !missing.is_empty() {
            self.query_count
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let rows = self.db.read(|c| {
                c.query_all(
                    "SELECT symbol, payload FROM dividend_plan_snapshots WHERE symbol = ANY($1)",
                    params![missing.as_slice()],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
                )
            })?;
            let mut fetched: HashMap<String, PlanSnapshot> = HashMap::with_capacity(rows.len());
            for (symbol, payload) in rows {
                fetched.insert(symbol, serde_json::from_str(&payload)?);
            }
            let now = Instant::now();
            let mut cache = self
                .cache
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            for symbol in missing {
                let snapshot = fetched.remove(&symbol).unwrap_or_default();
                cache.insert(symbol.clone(), (snapshot.clone(), now));
                results.insert(symbol, snapshot);
            }
        }
        Ok(results)
    }
    pub fn save_calendar_snapshot(&self, symbol: &str, snapshot: &PlanSnapshot) -> AppResult<()> {
        reject!(
            snapshot
                .attempted_at
                .as_ref()
                .is_none_or(|s| chrono::DateTime::parse_from_rfc3339(s).is_err())
                || snapshot
                    .fetched_at
                    .as_ref()
                    .is_some_and(|s| chrono::DateTime::parse_from_rfc3339(s).is_err())
                || snapshot.plans.iter().any(|p| p.symbol != symbol),
            "分红计划来源或采集时间无效"
        );
        self.db.conn()?.execute(
            "INSERT INTO dividend_plan_snapshots(symbol,payload) VALUES ($1,$2) ON CONFLICT(symbol) DO UPDATE SET payload=(CASE WHEN dividend_plan_snapshots.payload::jsonb->>'fetchedAt' IS NOT NULL AND (excluded.payload::jsonb->>'fetchedAt' IS NULL OR (dividend_plan_snapshots.payload::jsonb->>'fetchedAt')::timestamptz > (excluded.payload::jsonb->>'fetchedAt')::timestamptz) THEN jsonb_set(jsonb_set(excluded.payload::jsonb,'{plans}',dividend_plan_snapshots.payload::jsonb->'plans'),'{fetchedAt}',dividend_plan_snapshots.payload::jsonb->'fetchedAt') ELSE excluded.payload::jsonb END)::text WHERE (dividend_plan_snapshots.payload::jsonb->>'attemptedAt')::timestamptz <= (excluded.payload::jsonb->>'attemptedAt')::timestamptz",
            params![symbol, serde_json::to_string(snapshot)?],
        )?;
        self.cache
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(symbol);
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::market::dividend_plans::{tests::plan, PlanStage};
    #[test]
    fn calendar_snapshots_batches_into_one_query_caches_hits_and_invalidates_on_save() {
        let store = PublicDividendPlans::test();
        let syms: Vec<String> = (0..5).map(|i| format!("60000{i}.SS")).collect();
        for s in &syms[..3] {
            store
                .save_calendar_snapshot(
                    s,
                    &PlanSnapshot {
                        attempted_at: Some("2026-11-07T10:00:00Z".into()),
                        fetched_at: Some("2026-11-07T10:00:01Z".into()),
                        plans: vec![plan(s, PlanStage::Scheduled)],
                        refresh_failed: false,
                    },
                )
                .unwrap();
        }
        let first = store.calendar_snapshots(&syms).unwrap();
        assert_eq!((store.query_count(), first.len()), (1, 5));
        assert_eq!(store.calendar_snapshots(&syms).unwrap().len(), 5);
        assert_eq!(store.query_count(), 1);
        store
            .save_calendar_snapshot(
                &syms[4],
                &PlanSnapshot {
                    attempted_at: Some("2026-11-07T11:00:00Z".into()),
                    fetched_at: Some("2026-11-07T11:00:01Z".into()),
                    plans: vec![plan(&syms[4], PlanStage::Scheduled)],
                    refresh_failed: false,
                },
            )
            .unwrap();
        let third = store.calendar_snapshots(&syms).unwrap();
        assert_eq!((store.query_count(), third[&syms[4]].plans.len()), (2, 1));
    }
}
