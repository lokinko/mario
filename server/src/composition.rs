//! Process dependency assembly and ownership of public quote refresh tasks.
use crate::{
    application::portfolio::MarketServices,
    market_data::{EcbFxRateProvider, PublicMarketSource},
    models::market::{quotes::FxRateQuery, today},
    ports::market::FxRateProvider,
    AppResult,
};
use std::sync::Arc;

pub(crate) fn model_services() -> Arc<crate::application::model_settings::ModelServices> {
    Arc::new(crate::application::model_settings::ModelServices {
        connector: Arc::new(crate::ai::management::ModelConnectorAdapter),
        bridges: Arc::new(crate::ai::management::BridgeRegistryAdapter),
        catalog: Arc::new(crate::ai::model_catalog::OpenAiModelCatalog::default()),
        antigravity: Arc::new(crate::ai::management::AntigravityRuntimeAdapter),
        server: None,
    })
}

pub(crate) fn model_services_from_env(
) -> AppResult<Arc<crate::application::model_settings::ModelServices>> {
    let mut services = model_services();
    if let Some(key) = std::env::var("OPENAI_API_KEY")
        .ok()
        .filter(|key| !key.trim().is_empty())
    {
        Arc::get_mut(&mut services).unwrap().server =
            Some(crate::application::model_settings::ServerOpenAi::new(
                std::env::var("OPENAI_MODEL").unwrap_or_else(|_| "gpt-5.4".into()),
                key,
            )?);
    }
    Ok(services)
}

pub(crate) struct MarketRuntime {
    pub services: Arc<MarketServices>,
    pub public_prices: Arc<crate::application::public_prices::PublicPriceService>,
    pub watch_provider: Arc<dyn crate::ports::market::SecurityMarketProvider>,
    pub watch_catalog: Arc<crate::application::watch_catalog::WatchCatalogService>,
    pub dividend_calendar: Arc<crate::application::dividend_calendar::DividendCalendarService>,
    pub dividend_plans: Arc<crate::application::dividend_plans::PublicDividendPlanService>,
    pub announcements: Arc<crate::application::announcements::PublicAnnouncementService>,
    tasks: Vec<tokio::task::JoinHandle<()>>,
}
impl MarketRuntime {
    pub fn start_account_tasks(
        &mut self,
        accounts: Arc<crate::accounts::Accounts>,
        tenant_connections: Arc<crate::storage::ConnectionPool>,
    ) {
        let services = self.services.clone();
        let price_accounts = accounts.clone();
        let price_connections = tenant_connections.clone();
        // Stagger background tasks so boot on 2c4g hosts stays responsive instead of launching
        // hundreds of concurrent market refreshes and lock contentions simultaneously.
        self.tasks.push(tokio::spawn(async move {
            tracing::info!("holding closing price background checks started; first run in 30s and every 5 minutes");
            let mut interval = tokio::time::interval_at(
                tokio::time::Instant::now() + std::time::Duration::from_secs(30),
                std::time::Duration::from_secs(300),
            );
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                interval.tick().await;
                let users = match price_accounts.user_ids() {
                    Ok(users) => users,
                    Err(error) => {
                        tracing::warn!(%error, "closing price account enumeration failed");
                        continue;
                    }
                };
                for user in users {
                    let result = async {
                        let db = crate::db::Database::pooled(&price_connections, &user)?;
                        services.for_account(&db).refresh_closing_prices().await
                    }.await;
                    match result {
                        Ok(result) => {
                            tracing::info!(%user, updated = result.updated_count, failed = result.errors.len(), "holding closing price refresh completed");
                            for error in result.errors {
                                tracing::warn!(%user, %error, "holding closing price refresh failed; keeping prior valuation");
                            }
                        }
                        Err(error) => tracing::warn!(%user, %error, "account closing price refresh failed"),
                    }
                }
            }
        }));
        let catalog = self.watch_catalog.clone();
        let calendar = self.dividend_calendar.clone();
        let plans = self.dividend_plans.clone();
        self.tasks.push(tokio::spawn(async move {
            let mut interval = tokio::time::interval_at(
                tokio::time::Instant::now() + std::time::Duration::from_secs(90),
                std::time::Duration::from_secs(1800),
            );
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                interval.tick().await;
                if let Err(error) = catalog.refresh(None, false).await {
                    tracing::warn!(%error, "public catalogue refresh failed");
                }
                let plans_result = async {
                    let symbols = calendar
                        .companies(&[], crate::models::watch::calendar::CalendarScope::Public)?
                        .into_iter()
                        .map(|company| company.symbol)
                        .filter(|symbol| crate::models::market::is_a_share_stock(symbol))
                        .collect::<Vec<_>>();
                    plans.refresh(&symbols).await
                }
                .await;
                if let Err(error) = plans_result {
                    tracing::warn!(%error, "public dividend calendar refresh failed");
                }
            }
        }));
        let provider = self.watch_provider.clone();
        let plans = self.dividend_plans.clone();
        self.tasks.push(tokio::spawn(async move {
            let mut interval = tokio::time::interval_at(
                tokio::time::Instant::now() + std::time::Duration::from_secs(60),
                std::time::Duration::from_secs(1800),
            );
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                interval.tick().await;
                let users = match accounts.user_ids() {
                    Ok(users) => users,
                    Err(error) => {
                        tracing::warn!(%error, "observation account enumeration failed");
                        continue;
                    }
                };
                for user in users {
                    let result = async {
                        let db = crate::db::Database::pooled(&tenant_connections, &user)?;
                        let _lock = db.lock_account()?;
                        let symbols = db
                            .watch_entries()?
                            .into_iter()
                            .map(|entry| entry.input.symbol)
                            .collect::<Vec<_>>();
                        if let Err(error) = db.without_account_lock(plans.refresh(&symbols)).await? {
                            tracing::warn!(%error, "personal calendar refresh failed; price checks continue");
                        }
                        crate::application::watch::refresh(&db, provider.clone(), false).await?;
                        Ok::<_, crate::AppError>(())
                    }
                    .await;
                    if let Err(error) = result {
                        tracing::warn!(%error, "account observation refresh failed");
                    }
                }
            }
        }));
    }
    pub fn start_daily_review_task(
        &mut self,
        accounts: Arc<crate::accounts::Accounts>,
        tenant_connections: Arc<crate::storage::ConnectionPool>,
        model_services: Arc<crate::application::model_settings::ModelServices>,
        analysis_executor: Arc<dyn crate::ports::analysis::AnalysisExecutor>,
    ) {
        let announcements = self.announcements.clone();
        let plans = self.dividend_plans.clone();
        self.tasks.push(tokio::spawn(async move {
            tracing::info!("daily automated review background scheduler started; checking every 5 minutes");
            let mut interval = tokio::time::interval(std::time::Duration::from_secs(300));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            // Skip immediate boot tick so startup completes cleanly before first check.
            interval.tick().await;
            loop {
                interval.tick().await;
                let users = match accounts.user_ids() {
                    Ok(users) => users,
                    Err(error) => {
                        tracing::warn!(%error, "daily review account enumeration failed");
                        continue;
                    }
                };
                for user in users {
                    let result = async {
                        let db = crate::db::Database::pooled(&tenant_connections, &user)?;
                        let _lock = db.lock_account()?;
                        let service = crate::application::daily_review::DailyReviewService::new(
                            &db,
                            model_services.server.as_ref(),
                        );
                        let symbols = service.tracked_symbols()?;
                        if !symbols.is_empty() {
                            if let Err(error) = db
                                .without_account_lock(announcements.refresh(&symbols, false))
                                .await?
                            {
                                tracing::warn!(%user, %error, "background official announcement refresh failed; using cache");
                            }
                        }
                        if let Some(run) = service
                            .run_if_due(
                                chrono::Utc::now(),
                                announcements.as_ref(),
                                plans.as_ref(),
                                analysis_executor.as_ref(),
                            )
                            .await?
                        {
                            tracing::info!(
                                %user,
                                review_day = %run.review_day,
                                status = ?run.status,
                                items = run.item_count,
                                announcements = run.announcement_count,
                                "scheduled daily review completed"
                            );
                        }
                        Ok::<_, crate::AppError>(())
                    }
                    .await;
                    if let Err(error) = result {
                        tracing::warn!(%user, %error, "scheduled daily review check failed");
                    }
                }
            }
        }));
    }
    pub fn new(database_url: &str) -> AppResult<Self> {
        let public_dividends = Arc::new(crate::db::PublicDividends::postgres(
            database_url,
            &crate::market_data::watch_archive::initial_histories()?,
        )?);
        let fx = Arc::new(EcbFxRateProvider::new()?);
        let prices = Arc::new(crate::application::public_prices::PublicPriceService::new(
            Arc::new(crate::db::PublicPrices::postgres(database_url)?),
            Arc::new(PublicMarketSource::new()?),
        ));
        let services = Arc::new(MarketServices::new(fx.clone(), prices.clone()));
        let refresh_prices = prices.clone();
        let universe_source = crate::market_data::price_universe::Csi300Source::new()?;
        let price_task = tokio::spawn(async move {
            let mut interval = tokio::time::interval_at(
                tokio::time::Instant::now() + std::time::Duration::from_secs(15),
                std::time::Duration::from_secs(300),
            );
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                interval.tick().await;
                if let Err(error) = refresh_prices.refresh_universe(&universe_source).await {
                    tracing::warn!(%error,"CSI300 universe refresh failed; retaining prior scope");
                }
                refresh_prices.refresh_registered().await;
            }
        });
        let fx_task = tokio::spawn(async move {
            let mut interval = tokio::time::interval_at(
                tokio::time::Instant::now() + std::time::Duration::from_secs(5),
                std::time::Duration::from_secs(3600),
            );
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                interval.tick().await;
                let query = FxRateQuery {
                    from_currency: "USD".into(),
                    to_currency: "CNY".into(),
                    on_date: today(),
                };
                if let Err(error) = fx.quote(&query).await {
                    tracing::warn!(%error, "automatic FX refresh failed");
                }
            }
        });
        let public_source = Arc::new(crate::market_data::watch::PublicWatchProvider::new()?);
        let watch_provider: Arc<dyn crate::ports::market::SecurityMarketProvider> =
            Arc::new(crate::application::watch_market::SharedWatchProvider::new(
                public_source.clone(),
                public_dividends,
                prices.clone(),
            ));
        let public_watch = Arc::new(crate::db::PublicWatch::postgres(database_url)?);
        let dividend_plans = Arc::new(
            crate::application::dividend_plans::PublicDividendPlanService::new(
                Arc::new(crate::db::PublicDividendPlans::postgres(database_url)?),
                public_source,
            ),
        );
        let announcements = Arc::new(
            crate::application::announcements::PublicAnnouncementService::new(
                Arc::new(crate::db::PublicAnnouncements::postgres(database_url)?),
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
        ));
        Ok(Self {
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
        for task in &self.tasks {
            task.abort();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn ending_the_server_lifetime_cancels_both_refresh_tasks() {
        let runtime =
            MarketRuntime::new(&std::env::var("MARIO_TEST_DATABASE_URL").unwrap()).unwrap();
        let handles: Vec<_> = runtime
            .tasks
            .iter()
            .map(|task| task.abort_handle())
            .collect();
        drop(runtime);
        tokio::task::yield_now().await;
        assert!(handles.iter().all(|handle| handle.is_finished()));
    }
}
