//! Shared public catalogue checks. Personal watch history and alerts stay account-owned.
use crate::{
    db::PublicWatch,
    models::{
        market::is_a_share_stock,
        watch::{
            catalog::{Catalog, CatalogBoard, CatalogRow, CatalogSnapshot, Company},
            evaluate, WatchStatus,
        },
    },
    ports::market::{SecurityMarketProvider, SecuritySourceProvider},
    AppResult,
};
use chrono::{Datelike, NaiveDate, Utc};
use std::{collections::BTreeMap, sync::Arc, time::Duration};
use tokio::sync::{Mutex, Semaphore};

const REFRESH_CONCURRENCY: usize = 6;

pub(crate) struct WatchCatalogService {
    store: Arc<PublicWatch>,
    provider: Arc<dyn SecurityMarketProvider>,
    sources: Arc<dyn SecuritySourceProvider>,
    locks: Mutex<BTreeMap<String, Arc<Mutex<()>>>>,
}

impl WatchCatalogService {
    pub fn new(
        store: Arc<PublicWatch>,
        provider: Arc<dyn SecurityMarketProvider>,
        sources: Arc<dyn SecuritySourceProvider>,
    ) -> Self {
        Self {
            store,
            provider,
            sources,
            locks: Mutex::new(BTreeMap::new()),
        }
    }

    pub async fn resolve(&self, query: &str) -> AppResult<Company> {
        if query.trim().is_empty() || query.len() > 120 {
            return Err(crate::AppError::Validation(
                "请输入公司名称或沪深 A 股代码".into(),
            ));
        }
        let canonical = query.trim().to_uppercase().replace(".SH", ".SS");
        let (catalog, _) = self.store.catalog_shared()?;
        if let Some(company) = catalog
            .industries
            .iter()
            .flat_map(|i| &i.companies)
            .find(|c| c.symbol == canonical || c.name == canonical || c.symbol[..6] == canonical)
        {
            return Ok(company.clone());
        }
        self.sources.resolve(query).await.map(Company::from)
    }

    async fn repair_sources(self: &Arc<Self>, industry: Option<&str>) -> AppResult<()> {
        let (catalog, _) = self.store.catalog_shared()?;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
        let semaphore = Arc::new(Semaphore::new(REFRESH_CONCURRENCY));
        let mut work = tokio::task::JoinSet::new();
        for company in catalog
            .industries
            .iter()
            .filter(|i| industry.is_none_or(|id| i.id == id))
            .flat_map(|i| &i.companies)
            .filter(|c| is_a_share_stock(&c.symbol))
            .filter(|c| c.sources_checked_on.is_none() || c.sources.len() < 2)
        {
            let company = company.clone();
            let service = self.clone();
            let semaphore = semaphore.clone();
            work.spawn(async move {
                let Ok(_permit) = semaphore.acquire_owned().await else {
                    return Ok(());
                };
                match tokio::time::timeout_at(deadline, service.sources.resolve(&company.symbol)).await {
                    Ok(Ok(resolved)) => service.store.complete_sources(&company, &Company::from(resolved)),
                    Ok(Err(error)) => { tracing::warn!(symbol=%company.symbol, %error, "public company sources remain pending"); Ok(()) }
                    Err(_) => Ok(()),
                }
            });
        }
        while let Some(result) = work.join_next().await {
            result.map_err(|error| crate::AppError::MarketData(error.to_string()))??;
        }
        Ok(())
    }

    pub fn save(&self, catalog: &Catalog, revision: i64, user_id: &str) -> AppResult<CatalogBoard> {
        let mut catalog = catalog.clone();
        catalog.verified_on = Utc::now()
            .with_timezone(&chrono_tz::Asia::Shanghai)
            .date_naive()
            .to_string();
        self.store.save_catalog(&catalog, revision, user_id)?;
        self.board()
    }

    pub fn industries(&self) -> AppResult<Arc<std::collections::HashMap<String, String>>> {
        self.store.industries()
    }

    pub fn board(&self) -> AppResult<CatalogBoard> {
        let (catalog, revision) = self.store.catalog_shared()?;
        let summaries = self.store.summaries()?;
        let mut rows = Vec::new();
        for industry in &catalog.industries {
            for company in &industry.companies {
                rows.push(CatalogRow::new(
                    company.clone(),
                    industry.id.clone(),
                    summaries.get(&company.symbol).cloned().unwrap_or_default(),
                ));
            }
        }
        Ok(CatalogBoard::new((*catalog).clone(), rows, revision))
    }

    pub fn detail(&self, symbol: &str) -> AppResult<CatalogRow> {
        let symbol = crate::models::market::canonical_symbol(symbol)?;
        let (catalog, _) = self.store.catalog_shared()?;
        for industry in &catalog.industries {
            if let Some(company) = industry.companies.iter().find(|c| c.symbol == symbol) {
                return Ok(CatalogRow::new(
                    company.clone(),
                    industry.id.clone(),
                    self.store.get(&symbol)?,
                ));
            }
        }
        Err(crate::AppError::NotFound("公共目录中没有这家公司".into()))
    }

    pub async fn refresh(
        self: &Arc<Self>,
        industry: Option<&str>,
        force: bool,
    ) -> AppResult<CatalogBoard> {
        self.refresh_on(industry, force, super::watch::cutoff())
            .await
    }

    async fn refresh_on(
        self: &Arc<Self>,
        industry: Option<&str>,
        force: bool,
        day: NaiveDate,
    ) -> AppResult<CatalogBoard> {
        if let Some(id) = industry {
            self.store.catalog_shared()?.0.industry(id)?;
        }
        let (market, sources) = tokio::join!(
            self.refresh_market_on(industry, force, day),
            self.repair_sources(industry)
        );
        market?;
        sources?;
        self.board()
    }

    async fn refresh_market_on(
        self: &Arc<Self>,
        industry: Option<&str>,
        force: bool,
        day: NaiveDate,
    ) -> AppResult<CatalogBoard> {
        let (catalog, _) = self.store.catalog_shared()?;
        let companies: Vec<_> = match industry {
            Some(id) => catalog.industry(id)?.companies.iter().collect(),
            None => catalog
                .industries
                .iter()
                .flat_map(|i| &i.companies)
                .collect(),
        };
        if force {
            self.provider.invalidate().await;
        }
        let deadline = tokio::time::Instant::now() + Duration::from_secs(120);
        let semaphore = Arc::new(Semaphore::new(REFRESH_CONCURRENCY));
        let mut work = tokio::task::JoinSet::new();
        for company in companies
            .into_iter()
            .filter(|c| is_a_share_stock(&c.symbol))
        {
            let service = self.clone();
            let symbol = company.symbol.clone();
            let semaphore = semaphore.clone();
            work.spawn(async move {
                let Ok(_permit) = semaphore.acquire_owned().await else {
                    return Ok(());
                };
                match tokio::time::timeout_at(
                    deadline,
                    service.check(&symbol, day, force, deadline),
                )
                .await
                {
                    Ok(result) => result,
                    Err(error) => {
                        tracing::warn!(symbol, %error, "public catalogue refresh deadline reached");
                        Ok(())
                    }
                }
            });
        }
        while let Some(result) = work.join_next().await {
            result.map_err(|error| crate::AppError::MarketData(error.to_string()))??;
        }
        self.board()
    }

    async fn check(
        &self,
        symbol: &str,
        day: NaiveDate,
        force: bool,
        deadline: tokio::time::Instant,
    ) -> AppResult<()> {
        let before = self.store.get(symbol)?;
        let lock = self
            .locks
            .lock()
            .await
            .entry(symbol.into())
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone();
        let _guard = lock.lock().await;
        let previous = self.store.get(symbol)?;
        // A concurrent caller already refreshed this company while we were waiting.
        if previous.checked_at != before.checked_at {
            return Ok(());
        }
        let price_revision = self.provider.price_revision(symbol);
        let price_changed = price_revision.as_ref().is_some_and(|revision| {
            previous
                .latest
                .as_ref()
                .and_then(|o| o.price_revision.as_ref())
                != Some(revision)
        });
        if !force && !price_changed && !needs_check(&previous, day) {
            return Ok(());
        }
        let checked_at = Utc::now().to_rfc3339();
        let cached = self.provider.dividend_seed(symbol, day);
        let network = async {
            tokio::join!(self.provider.observation(symbol, day), async {
                if let Some(history) = cached.as_ref().filter(|h| h.basis.as_of >= day) {
                    return Ok(history.clone());
                }
                self.provider.dividends(symbol, day).await
            })
        };
        // Finish before the round's deadline so timeout state can be persisted.
        let (market, dividends) =
            tokio::time::timeout_at(deadline - Duration::from_millis(50), network)
                .await
                .unwrap_or_else(|_| {
                    (
                        Err(crate::AppError::MarketData("本次收盘检查超时".into())),
                        Err(crate::AppError::MarketData("分红检查超时".into())),
                    )
                });
        let dividend_failed = dividends.is_err();
        if let Err(error) = &dividends {
            tracing::warn!(symbol, %error, "public catalogue dividend check failed; retaining dated basis");
        }
        let latest = match market {
            Ok(mut data) => {
                if let Some(history) = dividends.ok().or(cached) {
                    data.dividends = Some(history.events);
                    data.dividend_basis = Some(history.basis);
                    data.sources.extend(history.sources);
                }
                let observation =
                    evaluate(&Default::default(), symbol, &data, day, checked_at.clone());
                if previous
                    .latest
                    .as_ref()
                    .is_some_and(|old| old.observed_on > observation.observed_on)
                {
                    previous.latest
                } else {
                    Some(observation)
                }
            }
            Err(error) => {
                tracing::warn!(symbol, %error, "public catalogue price check failed; retaining dated result");
                self.store.save(
                    symbol,
                    &CatalogSnapshot {
                        latest: previous.latest,
                        checked_at: Some(checked_at),
                        checked_for: Some(day.to_string()),
                        refresh_failed: true,
                    },
                )?;
                return Ok(());
            }
        };
        self.store.save(
            symbol,
            &CatalogSnapshot {
                latest,
                checked_at: Some(checked_at),
                checked_for: Some(day.to_string()),
                refresh_failed: dividend_failed,
            },
        )
    }
}

fn needs_check(snapshot: &CatalogSnapshot, day: NaiveDate) -> bool {
    snapshot.refresh_failed
        || snapshot.latest.as_ref().is_some_and(|o| {
            o.trend_window_years != Some(crate::models::watch::trends::WINDOW_YEARS)
        })
        || snapshot.checked_for.as_deref() != Some(day.to_string().as_str())
        || snapshot.latest.as_ref().is_none_or(|o| {
            o.status == WatchStatus::Incomplete
                || (day.weekday().num_days_from_monday() < 5 && o.observed_on < day.to_string())
        })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{
        db::Database,
        models::{
            market::{
                dividends::{DividendBasis, DividendHistory},
                series::SecurityMarketData,
            },
            watch::{tests::market_fixture, WatchInput},
        },
        AppError,
    };
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    struct TestSources;
    #[async_trait::async_trait]
    impl SecuritySourceProvider for TestSources {
        async fn resolve(
            &self,
            _: &str,
        ) -> AppResult<crate::models::market::securities::SecuritySources> {
            Err(AppError::MarketData("测试来源暂缺".into()))
        }
    }

    struct Source {
        prices: AtomicUsize,
        dividends: AtomicUsize,
        fail_price: AtomicBool,
        fail_dividend: AtomicBool,
        lagging: AtomicBool,
        delay: Duration,
    }

    impl Source {
        fn new() -> Self {
            Self {
                prices: AtomicUsize::new(0),
                dividends: AtomicUsize::new(0),
                fail_price: AtomicBool::new(false),
                fail_dividend: AtomicBool::new(false),
                lagging: AtomicBool::new(false),
                delay: Duration::from_millis(10),
            }
        }
    }

    #[async_trait::async_trait]
    impl SecurityMarketProvider for Source {
        async fn observation(&self, symbol: &str, day: NaiveDate) -> AppResult<SecurityMarketData> {
            self.prices.fetch_add(1, Ordering::SeqCst);
            tokio::time::sleep(self.delay).await;
            if symbol == "600036.SS" && self.fail_price.load(Ordering::SeqCst) {
                return Err(AppError::MarketData("测试价格失败".into()));
            }
            let (mut data, end) = market_fixture();
            let shift =
                day - end - chrono::Duration::days(i64::from(self.lagging.load(Ordering::SeqCst)));
            for date in &mut data.calendar {
                *date += shift;
            }
            for bar in &mut data.bars {
                bar.day += shift;
            }
            data.dividends = None;
            data.dividend_basis = None;
            Ok(data)
        }
        async fn dividends(&self, _: &str, day: NaiveDate) -> AppResult<DividendHistory> {
            self.dividends.fetch_add(1, Ordering::SeqCst);
            if self.fail_dividend.load(Ordering::SeqCst) {
                return Err(AppError::MarketData("测试分红失败".into()));
            }
            let (mut data, end) = market_fixture();
            let mut events = data.dividends.take().unwrap();
            for event in &mut events {
                event.ex_date += day - end;
                event.report_date = Some(event.ex_date - chrono::Duration::days(100));
            }
            Ok(DividendHistory {
                basis: DividendBasis {
                    as_of: day,
                    fetched_at: Utc::now().to_rfc3339(),
                },
                sources: vec!["https://example.test/dividends".into()],
                events,
            })
        }
    }

    fn banks() -> usize {
        Catalog::bundled()
            .unwrap()
            .industry("banks")
            .unwrap()
            .companies
            .len()
    }

    fn service(source: Arc<Source>) -> Arc<WatchCatalogService> {
        Arc::new(WatchCatalogService::new(
            Arc::new(PublicWatch::test()),
            source,
            Arc::new(TestSources),
        ))
    }

    pub(crate) fn fixture_service() -> Arc<WatchCatalogService> {
        service(Arc::new(Source::new()))
    }

    #[tokio::test]
    async fn beijing_constituent_is_resolvable_but_skipped_by_observation_refresh() {
        let source = Arc::new(Source::new());
        let service = service(source.clone());
        let board = service.board().unwrap();
        let mut catalog = board.catalog;
        let etfs = catalog
            .industries
            .iter_mut()
            .find(|i| i.id == "dividend-etfs")
            .unwrap();
        etfs.companies.retain(|c| c.symbol == "920599.BJ");
        service.save(&catalog, board.revision, "owner").unwrap();

        let company = service.resolve("同力股份").await.unwrap();
        assert_eq!(company.symbol, "920599.BJ");
        assert_eq!(service.detail("920599.bj").unwrap().company, company);
        service.refresh(Some("dividend-etfs"), true).await.unwrap();
        assert_eq!(source.prices.load(Ordering::SeqCst), 0);
        assert_eq!(source.dividends.load(Ordering::SeqCst), 0);
        assert!(service
            .detail(&company.symbol)
            .unwrap()
            .snapshot
            .checked_at
            .is_none());
    }

    #[tokio::test]
    async fn public_lists_use_summaries_but_details_keep_full_evidence_and_membership() {
        let source = Arc::new(Source::new());
        let service = service(source.clone());
        let board = service.refresh(Some("banks"), true).await.unwrap();
        let calls = source.prices.load(Ordering::SeqCst);
        let summary = board
            .rows
            .iter()
            .find(|r| r.snapshot.latest.is_some())
            .unwrap();
        assert!(summary.snapshot.latest.as_ref().unwrap().trends.is_none());
        let full = service.detail(&summary.company.symbol).unwrap();
        assert!(full.snapshot.latest.as_ref().unwrap().trends.is_some());
        assert!(full
            .snapshot
            .latest
            .as_ref()
            .unwrap()
            .dividend_history
            .is_some());
        assert_eq!(
            full.snapshot.latest.as_ref().unwrap().price,
            summary.snapshot.latest.as_ref().unwrap().price
        );
        assert!(service.detail("609999.SS").is_err());
        let symbol = full.company.symbol.clone();
        let mut catalog = board.catalog;
        for industry in &mut catalog.industries {
            industry.companies.retain(|c| c.symbol != symbol);
        }
        service
            .save(&catalog, board.revision, "test-superuser")
            .unwrap();
        assert!(service.detail(&symbol).is_err());
        assert!(!service.store.summaries().unwrap().contains_key(&symbol));
        assert_eq!(source.prices.load(Ordering::SeqCst), calls);
    }

    #[tokio::test]
    async fn missing_sources_save_without_evidence_and_retry_without_affecting_market_results() {
        struct Sources {
            fail: AtomicBool,
            resolved: Company,
        }
        #[async_trait::async_trait]
        impl SecuritySourceProvider for Sources {
            async fn resolve(
                &self,
                _: &str,
            ) -> AppResult<crate::models::market::securities::SecuritySources> {
                if self.fail.load(Ordering::SeqCst) {
                    return Err(AppError::MarketData("资料来源暂不可用".into()));
                }
                Ok(crate::models::market::securities::SecuritySources {
                    symbol: self.resolved.symbol.clone(),
                    name: self.resolved.name.clone(),
                    sources: self.resolved.sources.clone(),
                    sources_checked_on: self.resolved.sources_checked_on.clone(),
                })
            }
        }
        let store = Arc::new(PublicWatch::test());
        let (mut catalog, revision) = store.catalog().unwrap();
        let resolved = catalog.industries[0].companies[0].clone();
        catalog.industries[0].companies[0].sources.clear();
        catalog.industries[0].companies[0].sources_checked_on = None;
        store.save_catalog(&catalog, revision, "owner").unwrap();
        let sources = Arc::new(Sources {
            fail: AtomicBool::new(true),
            resolved,
        });
        let service = Arc::new(WatchCatalogService::new(
            store.clone(),
            Arc::new(Source::new()),
            sources.clone(),
        ));
        let before = store.catalog().unwrap().1;
        let day = market_fixture().1;
        let pending = service.refresh_on(Some("banks"), true, day).await.unwrap();
        assert!(pending.rows[0].snapshot.latest.is_some());
        assert!(pending.rows[0].company.sources_checked_on.is_none());
        assert_eq!(store.catalog().unwrap().1, before);
        sources.fail.store(false, Ordering::SeqCst);
        let filled = service.refresh_on(Some("banks"), false, day).await.unwrap();
        assert!(filled.rows[0].company.sources_checked_on.is_some());
        assert_eq!(store.catalog().unwrap().1, before + 1);
        assert!(filled.rows[0].snapshot.latest.is_some());
    }

    #[tokio::test]
    async fn maintenance_changes_the_live_pool_and_inflight_removal_does_not_restore_membership() {
        let source = Arc::new(Source::new());
        let service = service(source.clone());
        let board = service.board().unwrap();
        let mut catalog = board.catalog;
        let mut company = catalog.industries[0].companies[0].clone();
        company.symbol = "609998.SS".into();
        company.name = "浦发银行".into();
        catalog.industries[0].companies = vec![company];
        let added = service.save(&catalog, board.revision, "owner").unwrap();
        let checking = service.clone();
        let day = market_fixture().1;
        let task = tokio::spawn(async move { checking.refresh_on(Some("banks"), true, day).await });
        while source.prices.load(Ordering::SeqCst) == 0 {
            tokio::task::yield_now().await;
        }
        catalog.industries[0].companies.clear();
        service.save(&catalog, added.revision, "owner").unwrap();
        let finished = task.await.unwrap().unwrap();
        assert!(finished.catalog.industries[0].companies.is_empty());
        assert!(!finished
            .rows
            .iter()
            .any(|row| row.company.symbol == "609998.SS"));
        assert!(service.store.get("609998.SS").unwrap().latest.is_some());
        service.refresh_on(Some("banks"), true, day).await.unwrap();
        assert_eq!(source.prices.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn public_reads_and_refreshes_preserve_private_accounts_and_use_the_same_rules() {
        let first = Database::test();
        let second = Database::test();
        first
            .save_watch(WatchInput {
                symbol: "600036.SS".into(),
                name: "个人公司名".into(),
                thesis: "私有理由".into(),
            })
            .unwrap();
        first.set_watch_pinned("600036.SS", true).unwrap();
        let version = first.revision().unwrap();
        let source = Arc::new(Source::new());
        let service = service(source.clone());
        assert!(service
            .board()
            .unwrap()
            .rows
            .iter()
            .all(|r| r.snapshot.latest.is_none()));
        assert_eq!(source.prices.load(Ordering::SeqCst), 0);
        let day = market_fixture().1;
        let board = service.refresh_on(Some("banks"), false, day).await.unwrap();
        assert_eq!(source.prices.load(Ordering::SeqCst), banks());
        for row in &board.rows[..banks()] {
            let observation = row.snapshot.latest.as_ref().unwrap();
            assert_eq!(observation.status, WatchStatus::Attention);
            assert_eq!(observation.yield_pct, Some(5.0));
            assert_eq!(observation.observed_on, day.to_string());
            assert_eq!(
                row.dividend_prices
                    .iter()
                    .find(|p| p.yield_pct == 5.0)
                    .unwrap()
                    .price,
                "100.00"
            );
            assert_eq!(observation.sources.len(), 2);
        }
        assert!(board.rows[banks()..]
            .iter()
            .all(|r| r.snapshot.latest.is_none()));
        let serialized = serde_json::to_value(board).unwrap();
        for row in serialized["rows"].as_array().unwrap() {
            for key in ["entry", "thesis", "alert", "pinned", "gridPlan", "trades"] {
                assert!(row.get(key).is_none());
            }
        }
        assert_eq!(first.revision().unwrap(), version);
        let personal = first.watch_board(day).unwrap();
        assert!(personal.rows[0].latest.is_none());
        assert!(personal.weekly.is_empty());
        assert_eq!(personal.rows[0].entry.input.thesis, "私有理由");
        assert!(personal.rows[0].entry.pinned);
        assert!(second.watch_entries().unwrap().is_empty());
        service.refresh_on(Some("banks"), false, day).await.unwrap();
        assert_eq!(source.prices.load(Ordering::SeqCst), banks());
    }

    #[tokio::test]
    async fn concurrent_manual_rounds_coalesce_and_one_failure_retains_its_previous_date() {
        let source = Arc::new(Source::new());
        let service = service(source.clone());
        let day = market_fixture().1;
        let (a, b) = tokio::join!(
            service.refresh_on(Some("banks"), true, day),
            service.refresh_on(Some("banks"), true, day)
        );
        a.unwrap();
        b.unwrap();
        assert_eq!(source.prices.load(Ordering::SeqCst), banks());
        source.fail_price.store(true, Ordering::SeqCst);
        let next = day + chrono::Duration::days(3);
        let failed = service.refresh_on(Some("banks"), true, next).await.unwrap();
        assert!(failed.rows[0].snapshot.refresh_failed);
        assert_eq!(
            failed.rows[0].snapshot.latest.as_ref().unwrap().observed_on,
            day.to_string()
        );
        assert_eq!(
            failed.rows[1].snapshot.latest.as_ref().unwrap().observed_on,
            next.to_string()
        );
        source.fail_price.store(false, Ordering::SeqCst);
        let retried = service
            .refresh_on(Some("banks"), false, next)
            .await
            .unwrap();
        assert!(!retried.rows[0].snapshot.refresh_failed);
        assert_eq!(
            retried.rows[0]
                .snapshot
                .latest
                .as_ref()
                .unwrap()
                .observed_on,
            next.to_string()
        );
        assert_eq!(source.prices.load(Ordering::SeqCst), banks() * 2 + 1);
    }

    #[tokio::test]
    async fn unknown_dividends_and_lagging_trading_dates_are_not_upgraded_to_complete() {
        let source = Arc::new(Source::new());
        source.fail_dividend.store(true, Ordering::SeqCst);
        let service = service(source.clone());
        let day = market_fixture().1;
        let board = service.refresh_on(Some("banks"), false, day).await.unwrap();
        let row = &board.rows[0];
        assert_eq!(row.snapshot.latest.as_ref().unwrap().price, Some(100.0));
        assert!(row.snapshot.latest.as_ref().unwrap().daily.is_some());
        assert!(row.snapshot.latest.as_ref().unwrap().yield_pct.is_none());
        assert!(row.dividend_prices.is_empty());
        source.fail_dividend.store(false, Ordering::SeqCst);
        source.lagging.store(true, Ordering::SeqCst);
        let lagging = self::service(source.clone());
        lagging.refresh_on(Some("banks"), false, day).await.unwrap();
        let board = lagging.refresh_on(Some("banks"), false, day).await.unwrap();
        assert_eq!(source.prices.load(Ordering::SeqCst), banks() * 3);
        assert!(board.rows[0].snapshot.latest.as_ref().unwrap().observed_on < day.to_string());
        assert!(needs_check(&board.rows[0].snapshot, day));
    }

    #[tokio::test(start_paused = true)]
    async fn timeout_keeps_unknown_results_retryable_and_unknown_industries_do_no_work() {
        let mut source = Source::new();
        source.delay = Duration::from_secs(300);
        let source = Arc::new(source);
        let service = service(source.clone());
        let day = market_fixture().1;
        assert!(service
            .refresh_on(Some("unknown"), true, day)
            .await
            .is_err());
        assert_eq!(source.prices.load(Ordering::SeqCst), 0);
        let start = tokio::time::Instant::now();
        let board = service.refresh_on(Some("banks"), false, day).await.unwrap();
        assert!(start.elapsed() <= Duration::from_secs(120));
        assert!(board.rows[..banks()]
            .iter()
            .all(|r| r.snapshot.latest.is_none() && r.snapshot.refresh_failed));
    }
}
