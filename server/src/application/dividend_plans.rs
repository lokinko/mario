//! Market-owned public dividend-plan acquisition and cache reads.
use crate::ports::market::{DividendPlanProvider, DividendPlanReader};
use crate::AppResult;
use crate::{db::PublicDividendPlans, models::market::dividend_plans::PlanSnapshot, AppError};
use chrono::{NaiveDate, Utc};
use std::collections::BTreeMap;
use std::sync::{Arc, Weak};
use std::time::Duration;
use tokio::sync::{Mutex, Semaphore};
const REFRESH_CONCURRENCY: usize = 6;
st! { pub(crate) struct PublicDividendPlanService { store: Arc<PublicDividendPlans>, provider: Arc<dyn DividendPlanProvider>, locks: Mutex<BTreeMap<String, Weak<Mutex<()>>>> } }
impl PublicDividendPlanService {
    pub fn new(store: Arc<PublicDividendPlans>, provider: Arc<dyn DividendPlanProvider>) -> Self {
        Self {
            store,
            provider,
            locks: Mutex::new(BTreeMap::new()),
        }
    }
    pub async fn refresh(self: &Arc<Self>, symbols: &[String]) -> AppResult<()> {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(120);
        let day = Utc::now()
            .with_timezone(&chrono_tz::Asia::Shanghai)
            .date_naive();
        let symbols = symbols
            .iter()
            .map(|symbol| crate::models::market::canonical_symbol(symbol))
            .collect::<AppResult<std::collections::BTreeSet<_>>>()?;
        let semaphore = Arc::new(Semaphore::new(REFRESH_CONCURRENCY));
        let mut tasks = tokio::task::JoinSet::new();
        for symbol in symbols {
            let service = self.clone();
            let semaphore = semaphore.clone();
            tasks.spawn(async move {
                let Ok(_permit) = semaphore.acquire_owned().await else {
                    return Ok(());
                };
                service.check(&symbol, day, deadline).await
            });
        }
        while let Some(result) = tasks.join_next().await {
            result.map_err(|error| AppError::MarketData(error.to_string()))??;
        }
        Ok(())
    }
    async fn check(
        &self,
        symbol: &str,
        day: NaiveDate,
        deadline: tokio::time::Instant,
    ) -> AppResult<()> {
        let before = self.store.calendar_snapshot(symbol)?;
        let lock = {
            let mut locks = self.locks.lock().await;
            locks.retain(|_, lock| lock.strong_count() > 0);
            if let Some(lock) = locks.get(symbol).and_then(Weak::upgrade) {
                lock
            } else {
                let lock = Arc::new(Mutex::new(()));
                locks.insert(symbol.into(), Arc::downgrade(&lock));
                lock
            }
        };
        let Ok(_guard) = tokio::time::timeout_at(deadline, lock.lock()).await else {
            return Ok(());
        };
        let previous = self.store.calendar_snapshot(symbol)?;
        if previous.attempted_at != before.attempted_at || fresh(&previous) {
            return Ok(());
        }
        let attempted_at = Some(Utc::now().to_rfc3339());
        let result =
            tokio::time::timeout_at(deadline, self.provider.dividend_plans(symbol, day)).await;
        let snapshot = match result {
            Ok(Ok(plans)) if plans.iter().all(|plan| plan.symbol == symbol) => PlanSnapshot {
                plans,
                attempted_at,
                fetched_at: Some(Utc::now().to_rfc3339()),
                refresh_failed: false,
            },
            other => {
                tracing::warn!(symbol, result=?other, "dividend calendar source failed; retaining last successful plans");
                PlanSnapshot {
                    attempted_at,
                    refresh_failed: true,
                    ..previous
                }
            }
        };
        self.store.save_calendar_snapshot(symbol, &snapshot)
    }
}
fn fresh(snapshot: &PlanSnapshot) -> bool {
    let ttl = 24 * 60 * 60;
    snapshot
        .attempted_at
        .as_ref()
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .is_some_and(|date| (Utc::now() - date.with_timezone(&Utc)).num_seconds() < ttl)
}
impl DividendPlanReader for PublicDividendPlanService {
    fn snapshot(&self, symbol: &str) -> AppResult<PlanSnapshot> {
        self.store
            .calendar_snapshot(&crate::models::market::canonical_symbol(symbol)?)
    }
    fn snapshots(&self, symbols: &[String]) -> AppResult<BTreeMap<String, PlanSnapshot>> {
        if symbols.is_empty() {
            return Ok(BTreeMap::new());
        }
        let mut pairs = Vec::with_capacity(symbols.len());
        let mut canonical = Vec::with_capacity(symbols.len());
        for symbol in symbols {
            let normalized = crate::models::market::canonical_symbol(symbol)?;
            canonical.push(normalized.clone());
            pairs.push((symbol.clone(), normalized));
        }
        let fetched = self.store.calendar_snapshots(&canonical)?;
        let mut out = BTreeMap::new();
        for (original, normalized) in pairs {
            let snapshot = fetched.get(&normalized).cloned().unwrap_or_default();
            out.insert(original, snapshot);
        }
        Ok(out)
    }
}
#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::application::dividend_calendar::today;
    use crate::models::market::dividend_plans::{tests::plan, DividendPlan, PlanStage};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    st! { pub(crate) struct Source { pub(crate) calls: AtomicUsize, pub(crate) fail: AtomicBool } }
    #[async_trait::async_trait]
    impl DividendPlanProvider for Source {
        async fn dividend_plans(&self, symbol: &str, _: NaiveDate) -> AppResult<Vec<DividendPlan>> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_millis(10)).await;
            reject!(self.fail.load(Ordering::SeqCst), MarketData, "测试来源失败");
            let mut p = plan(symbol, PlanStage::Scheduled);
            (p.announced_on, p.record_date, p.ex_date) = (
                today(),
                Some(today() + chrono::Duration::days(2)),
                Some(today() + chrono::Duration::days(3)),
            );
            Ok(vec![p])
        }
    }
    #[tokio::test]
    async fn fetches_wait_a_day_after_success_or_failure_across_restarts() {
        let (store, source) = (
            Arc::new(PublicDividendPlans::test()),
            Arc::new(Source {
                calls: AtomicUsize::new(0),
                fail: AtomicBool::new(false),
            }),
        );
        for (sym, hrs, failed) in [
            ("600000.SS", 23, false),
            ("600001.SS", 23, true),
            ("600002.SS", 25, false),
            ("600003.SS", 25, true),
        ] {
            let at = (Utc::now() - chrono::Duration::hours(hrs)).to_rfc3339();
            store
                .save_calendar_snapshot(
                    sym,
                    &PlanSnapshot {
                        plans: vec![plan(sym, PlanStage::Scheduled)],
                        attempted_at: Some(at.clone()),
                        fetched_at: (!failed).then_some(at),
                        refresh_failed: failed,
                    },
                )
                .unwrap();
        }
        let svc = Arc::new(PublicDividendPlanService::new(
            store.clone(),
            source.clone(),
        ));
        let (recent, expired) = (
            vec!["600000.SS".into(), "600001.SS".into()],
            vec!["600002.SS".into(), "600003.SS".into()],
        );
        svc.refresh(&recent).await.unwrap();
        assert_eq!(source.calls.load(Ordering::SeqCst), 0);
        svc.refresh(&expired).await.unwrap();
        svc.refresh(&expired).await.unwrap();
        assert_eq!(source.calls.load(Ordering::SeqCst), 2);
        let restarted = Arc::new(PublicDividendPlanService::new(store, source.clone()));
        restarted.refresh(&recent).await.unwrap();
        restarted.refresh(&expired).await.unwrap();
        assert_eq!(source.calls.load(Ordering::SeqCst), 2);
        let fresh = vec!["600004.SS".into()];
        source.fail.store(true, Ordering::SeqCst);
        restarted.refresh(&fresh).await.unwrap();
        restarted.refresh(&fresh).await.unwrap();
        assert_eq!(source.calls.load(Ordering::SeqCst), 3);
    }
}
