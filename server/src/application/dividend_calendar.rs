//! User-owned company selection and calendar projection using cached public plans only.
use crate::models::watch::calendar::{companies, CalendarBoard, CalendarCompany, CalendarScope};
use crate::models::watch::WatchInput;
use crate::{db::PublicWatch, ports::market::DividendPlanReader, AppResult};
use chrono::{NaiveDate, Utc};
use std::sync::Arc;
st! { pub(crate) struct DividendCalendarService { store: Arc<PublicWatch>, plans: Arc<dyn DividendPlanReader> } }
pub(crate) fn today() -> NaiveDate {
    Utc::now()
        .with_timezone(&chrono_tz::Asia::Shanghai)
        .date_naive()
}
impl DividendCalendarService {
    pub fn new(store: Arc<PublicWatch>, plans: Arc<dyn DividendPlanReader>) -> Self {
        Self { store, plans }
    }
    pub fn companies(
        &self,
        personal: &[WatchInput],
        scope: CalendarScope,
    ) -> AppResult<Vec<CalendarCompany>> {
        let (catalog, _) = self.store.catalog_shared()?;
        Ok(companies(&catalog, personal, scope))
    }
    pub fn board(
        &self,
        personal: &[WatchInput],
        scope: CalendarScope,
        start: NaiveDate,
    ) -> AppResult<CalendarBoard> {
        let companies = self.companies(personal, scope)?;
        let symbols: Vec<String> = companies.iter().map(|c| c.symbol.clone()).collect();
        let mut by_symbol = self.plans.snapshots(&symbols)?;
        let snapshots = companies
            .into_iter()
            .map(|company| {
                let snapshot = by_symbol.remove(&company.symbol).unwrap_or_default();
                (company, snapshot)
            })
            .collect();
        CalendarBoard::build(start, today(), scope, snapshots)
    }
}
#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::application::dividend_plans::{tests::Source, PublicDividendPlanService};
    use crate::db::PublicDividendPlans;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    pub(crate) fn fixture_services(
    ) -> (Arc<DividendCalendarService>, Arc<PublicDividendPlanService>) {
        let plans = Arc::new(PublicDividendPlanService::new(
            Arc::new(PublicDividendPlans::test()),
            Arc::new(Source {
                calls: AtomicUsize::new(0),
                fail: AtomicBool::new(false),
            }),
        ));
        (
            Arc::new(DividendCalendarService::new(
                Arc::new(PublicWatch::test()),
                plans.clone(),
            )),
            plans,
        )
    }
    #[tokio::test]
    async fn scoped_reads_do_no_network_and_failures_keep_prior_plans_without_advancing_accounts() {
        let (store, source) = (
            Arc::new(PublicDividendPlans::test()),
            Arc::new(Source {
                calls: AtomicUsize::new(0),
                fail: AtomicBool::new(false),
            }),
        );
        let plans = Arc::new(PublicDividendPlanService::new(
            store.clone(),
            source.clone(),
        ));
        let svc = Arc::new(DividendCalendarService::new(
            Arc::new(PublicWatch::test()),
            plans.clone(),
        ));
        let (a, b) = (crate::db::Database::test(), crate::db::Database::test());
        let input = WatchInput {
            symbol: "600000.SS".into(),
            name: "私有自选名称".into(),
            thesis: "私有理由".into(),
        };
        a.save_watch(input.clone()).unwrap();
        let rev = a.revision().unwrap();
        assert!(svc
            .board(
                std::slice::from_ref(&input),
                CalendarScope::Favorites,
                today()
            )
            .unwrap()
            .entries
            .is_empty());
        assert_eq!(source.calls.load(Ordering::SeqCst), 0);
        let syms = vec![input.symbol.clone()];
        let (x, y) = tokio::join!(plans.refresh(&syms), plans.refresh(&syms));
        x.unwrap();
        y.unwrap();
        assert_eq!(
            (
                source.calls.load(Ordering::SeqCst),
                svc.board(
                    std::slice::from_ref(&input),
                    CalendarScope::Favorites,
                    today()
                )
                .unwrap()
                .entries
                .len()
            ),
            (1, 1)
        );
        assert!(svc
            .board(&[], CalendarScope::Favorites, today())
            .unwrap()
            .entries
            .is_empty());
        let stale_in = WatchInput {
            symbol: "600001.SS".into(),
            ..input.clone()
        };
        let mut stale = store.calendar_snapshot(&input.symbol).unwrap();
        stale.attempted_at = Some((Utc::now() - chrono::Duration::hours(25)).to_rfc3339());
        stale
            .plans
            .iter_mut()
            .for_each(|p| p.symbol = stale_in.symbol.clone());
        store
            .save_calendar_snapshot(&stale_in.symbol, &stale)
            .unwrap();
        source.fail.store(true, Ordering::SeqCst);
        plans
            .refresh(std::slice::from_ref(&stale_in.symbol))
            .await
            .unwrap();
        assert_eq!(source.calls.load(Ordering::SeqCst), 2);
        let board = svc
            .board(&[stale_in], CalendarScope::Favorites, today())
            .unwrap();
        assert!(
            board.entries.len() == 1
                && board.coverage[0].refresh_failed
                && a.revision().unwrap() == rev
                && b.watch_entries().unwrap().is_empty()
        );
    }

    #[test]
    fn public_board_reads_full_catalog_in_at_most_one_plan_query() {
        let watch_store = Arc::new(PublicWatch::test());
        let plan_store = Arc::new(PublicDividendPlans::test());
        let plans = Arc::new(PublicDividendPlanService::new(
            plan_store.clone(),
            Arc::new(Source {
                calls: AtomicUsize::new(0),
                fail: AtomicBool::new(false),
            }),
        ));
        let service = DividendCalendarService::new(watch_store.clone(), plans);

        let first = service.board(&[], CalendarScope::Public, today()).unwrap();
        let expected = watch_store.industries().unwrap();
        assert_eq!(first.coverage.len(), expected.len());
        assert!(first
            .coverage
            .iter()
            .all(|item| expected.contains_key(&item.company.symbol)));
        assert_eq!(first.coverage.len(), 70);
        assert_eq!(plan_store.query_count(), 1);
        assert_eq!(watch_store.catalog_load_count(), 1);

        // Repeated read hits both catalog and plan memory caches with 0 additional queries.
        let second = service.board(&[], CalendarScope::Public, today()).unwrap();
        assert_eq!(second.coverage.len(), first.coverage.len());
        assert_eq!(plan_store.query_count(), 1);
        assert_eq!(watch_store.catalog_load_count(), 1);
    }
}
