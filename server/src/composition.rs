//! Process dependency assembly and staggered background refresh tasks for 2c4g stability.
use crate::accounts::Accounts;
use crate::application::model_settings::{ModelServices, ServerOpenAi};
use crate::application::portfolio::MarketServices;
use crate::application::public_prices::PublicPriceService;
use crate::market_data::{EcbFxRateProvider, PublicMarketSource};
use crate::models::market::{quotes::FxRateQuery, today};
use crate::ports::market::{FxRateProvider, SecurityMarketProvider};
use crate::storage::ConnectionPool;
use crate::{AppError as E, AppResult as R};
use std::{sync::Arc, time::Duration};
fn staggered_interval(delay_secs: u64, period_secs: u64) -> tokio::time::Interval {
    let mut iv = tokio::time::interval_at(
        tokio::time::Instant::now() + Duration::from_secs(delay_secs),
        Duration::from_secs(period_secs),
    );
    iv.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    iv
}
pub(crate) fn model_services() -> Arc<ModelServices> {
    Arc::new(ModelServices {
        connector: Arc::new(crate::ai::management::ModelConnectorAdapter),
        bridges: Arc::new(crate::ai::management::BridgeRegistryAdapter),
        catalog: Arc::new(crate::ai::model_catalog::OpenAiModelCatalog::default()),
        antigravity: Arc::new(crate::ai::management::AntigravityRuntimeAdapter),
        server: None,
    })
}
pub(crate) fn model_services_from_env() -> R<Arc<ModelServices>> {
    let mut services = model_services();
    if let Some(key) = std::env::var("OPENAI_API_KEY")
        .ok()
        .filter(|k| !k.trim().is_empty())
    {
        let model = std::env::var("OPENAI_MODEL").unwrap_or_else(|_| "gpt-5.4".into());
        Arc::get_mut(&mut services).unwrap().server = Some(ServerOpenAi::new(model, key)?);
    }
    Ok(services)
}
st! { pub(crate) struct MarketRuntime { pub annuals: Arc<crate::application::annuals::AnnualService>, pub services: Arc<MarketServices>, pub public_prices: Arc<PublicPriceService>, pub watch_provider: Arc<dyn SecurityMarketProvider>, pub watch_catalog: Arc<crate::application::watch_catalog::WatchCatalogService>, pub dividend_calendar: Arc<crate::application::dividend_calendar::DividendCalendarService>, pub dividend_plans: Arc<crate::application::dividend_plans::PublicDividendPlanService>, pub announcements: Arc<crate::application::announcements::PublicAnnouncementService>, tasks: Vec<tokio::task::JoinHandle<()>> } }
impl MarketRuntime {
    pub fn start_account_tasks(&mut self, accounts: Arc<Accounts>, pool: Arc<ConnectionPool>) {
        let (annuals, calendar, owners, connections) = (
            self.annuals.clone(),
            self.dividend_calendar.clone(),
            accounts.clone(),
            pool.clone(),
        );
        self.tasks.push(tokio::spawn(async move {
            let mut iv = staggered_interval(45, 1800);
            loop {
                iv.tick().await;
                let mut symbols = std::collections::BTreeSet::new();
                match calendar.companies(&[], crate::models::watch::calendar::CalendarScope::Public)
                {
                    Ok(companies) => symbols.extend(companies.into_iter().map(|c| c.symbol)),
                    Err(error) => tracing::warn!(%error, "annual catalog scope unavailable"),
                }
                for user in owners.user_ids().unwrap_or_default() {
                    match crate::db::Database::pooled(&connections, &user)
                        .and_then(|db| db.watch_entries())
                    {
                        Ok(entries) => symbols.extend(entries.into_iter().map(|e| e.input.symbol)),
                        Err(error) => tracing::warn!(%error, "personal annual scope unavailable"),
                    }
                }
                if let Err(error) = annuals
                    .refresh(&symbols.into_iter().collect::<Vec<_>>())
                    .await
                {
                    tracing::warn!(%error,"annual report refresh failed");
                }
            }
        }));
        let (services, acc1, pool1) = (self.services.clone(), accounts.clone(), pool.clone());
        self.tasks.push(tokio::spawn(async move {
            tracing::info!("holding closing price background checks started; first run in 30s and every 5 minutes");
            let mut iv = staggered_interval(30, 300);
            loop {
                iv.tick().await;
                for user in acc1.user_ids().unwrap_or_default() {
                    let res = async { services.for_account(&crate::db::Database::pooled(&pool1, &user)?).refresh_closing_prices().await }.await;
                    match res {
                        Ok(r) => tracing::info!(%user, updated = r.updated_count, failed = r.errors.len(), "closing price refresh"),
                        Err(error) => tracing::warn!(%user, %error, "account closing price refresh failed"),
                    }
                }
            }
        }));
        let (catalog, calendar, plans) = (
            self.watch_catalog.clone(),
            self.dividend_calendar.clone(),
            self.dividend_plans.clone(),
        );
        self.tasks.push(tokio::spawn(async move {
            let mut iv = staggered_interval(90, 1800);
            loop {
                iv.tick().await;
                let (m, p) = tokio::join!(catalog.refresh(None, false), async {
                    let syms: Vec<_> = calendar
                        .companies(&[], crate::models::watch::calendar::CalendarScope::Public)?
                        .into_iter()
                        .map(|c| c.symbol)
                        .filter(|s| crate::models::market::is_a_share_stock(s))
                        .collect();
                    plans.refresh(&syms).await
                });
                if let Err(error) = m {
                    tracing::warn!(%error, "public catalogue refresh failed");
                }
                if let Err(error) = p {
                    tracing::warn!(%error, "public dividend calendar refresh failed");
                }
            }
        }));
        let (provider, plans) = (self.watch_provider.clone(), self.dividend_plans.clone());
        self.tasks.push(tokio::spawn(async move {
            let mut iv = staggered_interval(60, 1800);
            loop {
                iv.tick().await;
                for user in accounts.user_ids().unwrap_or_default() {
                    let res = async {
                        let db = crate::db::Database::pooled(&pool, &user)?;
                        let _lock = db.lock_account()?;
                        let syms: Vec<_> = db
                            .watch_entries()?
                            .into_iter()
                            .map(|e| e.input.symbol)
                            .collect();
                        if let Err(error) = db.without_account_lock(plans.refresh(&syms)).await? {
                            tracing::warn!(%error, "personal calendar refresh failed");
                        }
                        crate::application::watch::refresh(&db, provider.clone(), false).await?;
                        Ok::<_, E>(())
                    }
                    .await;
                    if let Err(error) = res {
                        tracing::warn!(%error, "account observation refresh failed");
                    }
                }
            }
        }));
    }
    pub fn start_daily_review_task(
        &mut self,
        accounts: Arc<Accounts>,
        pool: Arc<ConnectionPool>,
        ms: Arc<ModelServices>,
        exec: Arc<dyn crate::ports::analysis::AnalysisExecutor>,
    ) {
        let (announcements, plans) = (self.announcements.clone(), self.dividend_plans.clone());
        self.tasks.push(tokio::spawn(async move {
            let mut iv = staggered_interval(300, 300);
            loop {
                iv.tick().await;
                for user in accounts.user_ids().unwrap_or_default() {
                    let res = async {
                        let db = crate::db::Database::pooled(&pool, &user)?;
                        let _lock = db.lock_account()?;
                        let svc = crate::application::daily_review::DailyReviewService::new(&db, ms.server.as_ref());
                        let syms = svc.tracked_symbols()?;
                        if !syms.is_empty() {
                            if let Err(error) = db.without_account_lock(announcements.refresh(&syms, false)).await? {
                                tracing::warn!(%user, %error, "announcement refresh failed");
                            }
                        }
                        if let Some(run) = svc.run_if_due(chrono::Utc::now(), announcements.as_ref(), plans.as_ref(), exec.as_ref()).await? {
                            tracing::info!(%user, review_day = %run.review_day, items = run.item_count, "scheduled daily review completed");
                        }
                        Ok::<_, E>(())
                    }.await;
                    if let Err(error) = res { tracing::warn!(%user, %error, "scheduled daily review check failed"); }
                }
            }
        }));
    }
    pub fn new(database_url: &str) -> R<Self> {
        let (public_dividends, public_prices_db, public_watch, public_plans_db, public_ann_db) =
            std::thread::scope(|s| -> R<_> {
                let d = s.spawn(|| {
                    crate::db::PublicDividends::postgres(
                        database_url,
                        &crate::market_data::watch_archive::initial_histories()?,
                    )
                });
                let p = s.spawn(|| crate::db::PublicPrices::postgres(database_url));
                let w = s.spawn(|| crate::db::PublicWatch::postgres(database_url));
                let pl = s.spawn(|| crate::db::PublicDividendPlans::postgres(database_url));
                let a = s.spawn(|| crate::db::PublicAnnouncements::postgres(database_url));
                Ok((
                    Arc::new(d.join().unwrap()?),
                    Arc::new(p.join().unwrap()?),
                    Arc::new(w.join().unwrap()?),
                    Arc::new(pl.join().unwrap()?),
                    Arc::new(a.join().unwrap()?),
                ))
            })?;
        let annuals = Arc::new(crate::application::annuals::AnnualService::new(
            Arc::new(crate::db::PublicAnnuals::postgres(database_url)?),
            Arc::new(crate::market_data::annuals::EastmoneyAnnuals::new()?),
            public_dividends.clone(),
            public_prices_db.clone(),
        ));
        let fx = Arc::new(EcbFxRateProvider::new()?);
        let prices = Arc::new(PublicPriceService::new(
            public_prices_db,
            Arc::new(PublicMarketSource::new()?),
        ));
        let services = Arc::new(MarketServices::new(fx.clone(), prices.clone()));
        let (refresh_prices, universe_source) = (
            prices.clone(),
            crate::market_data::price_universe::Csi300Source::new()?,
        );
        let price_task = tokio::spawn(async move {
            let mut iv = staggered_interval(15, 300);
            loop {
                iv.tick().await;
                if let Err(error) = refresh_prices.refresh_universe(&universe_source).await {
                    tracing::warn!(%error, "CSI300 universe refresh failed");
                }
                refresh_prices.refresh_registered().await;
            }
        });
        let fx_task = tokio::spawn(async move {
            let mut iv = staggered_interval(5, 3600);
            loop {
                iv.tick().await;
                let q = FxRateQuery {
                    from_currency: "USD".into(),
                    to_currency: "CNY".into(),
                    on_date: today(),
                };
                if let Err(error) = fx.quote(&q).await {
                    tracing::warn!(%error, "automatic FX refresh failed");
                }
            }
        });
        let public_source = Arc::new(crate::market_data::watch::PublicWatchProvider::new()?);
        let watch_provider: Arc<dyn SecurityMarketProvider> =
            Arc::new(crate::application::watch_market::SharedWatchProvider::new(
                public_source.clone(),
                public_dividends,
                prices.clone(),
            ));
        let dividend_plans = Arc::new(
            crate::application::dividend_plans::PublicDividendPlanService::new(
                public_plans_db,
                public_source,
            ),
        );
        let announcements = Arc::new(
            crate::application::announcements::PublicAnnouncementService::new(
                public_ann_db,
                Arc::new(crate::market_data::announcements::CninfoAnnouncementProvider::new()?),
            ),
        );
        let dividend_calendar = Arc::new(
            crate::application::dividend_calendar::DividendCalendarService::new(
                public_watch.clone(),
                dividend_plans.clone(),
            ),
        );
        let watch_catalog = Arc::new(crate::application::watch_catalog::WatchCatalogService::new(
            public_watch,
            watch_provider.clone(),
            Arc::new(crate::market_data::watch_catalog::PublicCatalogSources::new()?),
            annuals.clone(),
        ));
        Ok(Self {
            annuals,
            services,
            public_prices: prices,
            watch_provider,
            watch_catalog,
            dividend_calendar,
            dividend_plans,
            announcements,
            tasks: vec![price_task, fx_task],
        })
    }
}
impl Drop for MarketRuntime {
    fn drop(&mut self) {
        for t in &self.tasks {
            t.abort();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn catalog_symbols() -> Vec<String> {
        crate::models::watch::catalog::Catalog::bundled()
            .unwrap()
            .industries
            .into_iter()
            .flat_map(|i| i.companies)
            .map(|c| c.symbol)
            .filter(|s| crate::models::market::is_a_share_stock(s))
            .collect()
    }

    #[tokio::test]
    #[ignore = "requires the live implemented-dividend provider"]
    async fn live_dividend_catalog_coverage() {
        let symbols = catalog_symbols();
        let source = crate::market_data::watch::PublicWatchProvider::new().unwrap();
        let mut facts = crate::models::market::annuals::WatchFacts::default();
        let today = crate::application::dividend_calendar::today();
        let mut unavailable = Vec::new();
        let mut unknown = Vec::new();
        for symbol in &symbols {
            match source.dividends(symbol, today).await {
                Ok(history) => {
                    facts.dividends.insert(symbol.clone(), history);
                }
                Err(_) => {
                    unavailable.push(symbol.as_str());
                }
            }
            if crate::models::watch::screen::project(symbol, None, &facts, today, false)
                .continuous_dividends
                .is_none()
            {
                unknown.push(symbol.as_str());
            }
            tokio::time::sleep(std::time::Duration::from_millis(800)).await;
        }
        println!(
            "five-year dividends decidable: {}/{}; unavailable: {:?}; unknown: {:?}",
            symbols.len() - unknown.len(),
            symbols.len(),
            unavailable,
            unknown
        );
        assert!(
            unavailable.is_empty(),
            "provider failure must be distinguished from insufficient company history"
        );
    }
    #[tokio::test]
    #[ignore = "requires the live annual report provider and disposable PostgreSQL"]
    async fn live_annual_catalog_coverage() {
        use crate::ports::market::WatchFactsReader;
        let symbols = catalog_symbols();
        let service = crate::application::annuals::AnnualService::new(
            Arc::new(crate::db::PublicAnnuals::test()),
            Arc::new(crate::market_data::annuals::EastmoneyAnnuals::new().unwrap()),
            Arc::new(crate::db::PublicDividends::test()),
            Arc::new(crate::db::PublicPrices::test()),
        );
        service.refresh(&symbols).await.unwrap();
        let today = crate::application::dividend_calendar::today();
        let facts = service.facts(&symbols, today);
        let mut incomplete = Vec::new();
        for symbol in &symbols {
            let screen = crate::models::watch::screen::project(symbol, None, &facts, today, true);
            if screen.annual_refresh_failed
                || screen.profitable.is_none()
                || screen.roe_passed.is_none()
            {
                incomplete.push(symbol.as_str());
            }
        }
        println!(
            "annual reports usable for both checks: {}/{}; missing: {:?}",
            symbols.len() - incomplete.len(),
            symbols.len(),
            incomplete
        );
        assert!(incomplete.is_empty());
    }
    #[tokio::test]
    async fn ending_the_server_lifetime_cancels_both_refresh_tasks() {
        let rt = MarketRuntime::new(&std::env::var("MARIO_TEST_DATABASE_URL").unwrap()).unwrap();
        let handles: Vec<_> = rt.tasks.iter().map(|t| t.abort_handle()).collect();
        drop(rt);
        tokio::task::yield_now().await;
        assert!(handles.iter().all(|h| h.is_finished()));
    }
}
