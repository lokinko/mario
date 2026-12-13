//! Shared public catalogue checks. Personal watch history and alerts stay account-owned.
use crate::db::PublicWatch;
use crate::models::market::is_a_share_stock;
use crate::models::watch::catalog::{Catalog, CatalogBoard, CatalogRow, CatalogSnapshot, Company};
use crate::models::watch::{evaluate, WatchStatus};
use crate::ports::market::{SecurityMarketProvider, SecuritySourceProvider, WatchFactsReader};
use crate::{AppError as E, AppResult as R};
use chrono::{Datelike, NaiveDate, Utc};
use std::{collections::BTreeMap, sync::Arc, time::Duration};
use tokio::sync::{Mutex, Semaphore};
const REFRESH_CONCURRENCY: usize = 6;
st! { pub(crate) struct WatchCatalogService { store: Arc<PublicWatch>, provider: Arc<dyn SecurityMarketProvider>, sources: Arc<dyn SecuritySourceProvider>, facts: Arc<dyn WatchFactsReader>, locks: Mutex<BTreeMap<String, Arc<Mutex<()>>>> } }
impl WatchCatalogService {
    pub fn new(
        store: Arc<PublicWatch>,
        provider: Arc<dyn SecurityMarketProvider>,
        sources: Arc<dyn SecuritySourceProvider>,
        facts: Arc<dyn WatchFactsReader>,
    ) -> Self {
        Self {
            store,
            provider,
            sources,
            facts,
            locks: Mutex::new(BTreeMap::new()),
        }
    }
    pub fn screen_personal(&self, rows: &mut [crate::models::watch::WatchRow], detail: bool) {
        let symbols: Vec<_> = rows.iter().map(|r| r.entry.input.symbol.clone()).collect();
        let facts = self.facts.facts(&symbols, super::watch::cutoff());
        let today = crate::application::dividend_calendar::today();
        for row in rows {
            row.screen = Some(crate::models::watch::screen::project(
                &row.entry.input.symbol,
                row.latest.as_ref(),
                &facts,
                today,
                detail,
            ));
        }
    }
    pub fn screen_catalog(&self, rows: &mut [CatalogRow], detail: bool) {
        let symbols: Vec<_> = rows.iter().map(|r| r.company.symbol.clone()).collect();
        let facts = self.facts.facts(&symbols, super::watch::cutoff());
        let today = crate::application::dividend_calendar::today();
        for row in rows {
            row.screen = Some(crate::models::watch::screen::project(
                &row.company.symbol,
                row.snapshot.latest.as_ref(),
                &facts,
                today,
                detail,
            ));
        }
    }
    pub async fn resolve(&self, query: &str) -> R<Company> {
        reject!(
            query.trim().is_empty() || query.len() > 120,
            "请输入公司名称或沪深 A 股代码"
        );
        let canonical = query.trim().to_uppercase().replace(".SH", ".SS");
        let (catalog, _) = self.store.catalog_shared()?;
        if let Some(c) = catalog
            .industries
            .iter()
            .flat_map(|i| &i.companies)
            .find(|c| c.symbol == canonical || c.name == canonical || c.symbol[..6] == canonical)
        {
            return Ok(c.clone());
        }
        self.sources.resolve(query).await.map(Company::from)
    }
    async fn repair_sources(self: &Arc<Self>, industry: Option<&str>) -> R<()> {
        let (catalog, _) = self.store.catalog_shared()?;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
        let semaphore = Arc::new(Semaphore::new(REFRESH_CONCURRENCY));
        let mut work = tokio::task::JoinSet::new();
        for c in catalog
            .industries
            .iter()
            .filter(|i| industry.is_none_or(|id| i.id == id))
            .flat_map(|i| &i.companies)
            .filter(|c| {
                is_a_share_stock(&c.symbol)
                    && (c.sources_checked_on.is_none() || c.sources.len() < 2)
            })
        {
            let (c, svc, semaphore) = (c.clone(), self.clone(), semaphore.clone());
            work.spawn(async move {
                let Ok(_permit) = semaphore.acquire_owned().await else {
                    return Ok(());
                };
                match tokio::time::timeout_at(deadline, svc.sources.resolve(&c.symbol)).await {
                    Ok(Ok(resolved)) => svc.store.complete_sources(&c, &Company::from(resolved)),
                    Ok(Err(error)) => { tracing::warn!(symbol=%c.symbol, %error, "public company sources remain pending"); Ok(()) }
                    Err(_) => Ok(()),
                }
            });
        }
        while let Some(res) = work.join_next().await {
            res.map_err(|e| E::MarketData(e.to_string()))??;
        }
        Ok(())
    }
    pub fn save(&self, catalog: &Catalog, revision: i64, user_id: &str) -> R<CatalogBoard> {
        let mut catalog = catalog.clone();
        catalog.verified_on = Utc::now()
            .with_timezone(&chrono_tz::Asia::Shanghai)
            .date_naive()
            .to_string();
        self.store.save_catalog(&catalog, revision, user_id)?;
        self.board()
    }
    pub fn industries(&self) -> R<Arc<std::collections::HashMap<String, String>>> {
        self.store.industries()
    }
    pub fn board(&self) -> R<CatalogBoard> {
        let (catalog, revision) = self.store.catalog_shared()?;
        let summaries = self.store.summaries()?;
        let mut rows = Vec::new();
        for i in &catalog.industries {
            for c in &i.companies {
                rows.push(CatalogRow::new(
                    c.clone(),
                    i.id.clone(),
                    summaries.get(&c.symbol).cloned().unwrap_or_default(),
                ));
            }
        }
        Ok(CatalogBoard::new((*catalog).clone(), rows, revision))
    }
    pub fn detail(&self, symbol: &str) -> R<CatalogRow> {
        let symbol = crate::models::market::canonical_symbol(symbol)?;
        let (catalog, _) = self.store.catalog_shared()?;
        for i in &catalog.industries {
            if let Some(c) = i.companies.iter().find(|c| c.symbol == symbol) {
                return Ok(CatalogRow::new(
                    c.clone(),
                    i.id.clone(),
                    self.store.get(&symbol)?,
                ));
            }
        }
        Err(E::NotFound("公共目录中没有这家公司".into()))
    }
    pub async fn refresh(self: &Arc<Self>, industry: Option<&str>, force: bool) -> R<CatalogBoard> {
        self.refresh_on(industry, force, super::watch::cutoff())
            .await
    }
    async fn refresh_on(
        self: &Arc<Self>,
        ind: Option<&str>,
        force: bool,
        day: NaiveDate,
    ) -> R<CatalogBoard> {
        if let Some(id) = ind {
            self.store.catalog_shared()?.0.industry(id)?;
        }
        let (market, sources) = tokio::join!(
            self.refresh_market_on(ind, force, day),
            self.repair_sources(ind)
        );
        market?;
        sources?;
        self.board()
    }
    async fn refresh_market_on(
        self: &Arc<Self>,
        ind: Option<&str>,
        force: bool,
        day: NaiveDate,
    ) -> R<CatalogBoard> {
        let (catalog, _) = self.store.catalog_shared()?;
        let companies: Vec<_> = match ind {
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
        for c in companies
            .into_iter()
            .filter(|c| is_a_share_stock(&c.symbol))
        {
            let (svc, symbol, semaphore) = (self.clone(), c.symbol.clone(), semaphore.clone());
            work.spawn(async move {
                let Ok(_permit) = semaphore.acquire_owned().await else {
                    return Ok(());
                };
                match tokio::time::timeout_at(deadline, svc.check(&symbol, day, force, deadline))
                    .await
                {
                    Ok(res) => res,
                    Err(error) => {
                        tracing::warn!(symbol, %error, "public catalogue refresh deadline reached");
                        Ok(())
                    }
                }
            });
        }
        while let Some(res) = work.join_next().await {
            res.map_err(|e| E::MarketData(e.to_string()))??;
        }
        self.board()
    }
    async fn check(
        &self,
        symbol: &str,
        day: NaiveDate,
        force: bool,
        deadline: tokio::time::Instant,
    ) -> R<()> {
        let before = self.store.get(symbol)?;
        let lock = self
            .locks
            .lock()
            .await
            .entry(symbol.into())
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone();
        let _guard = lock.lock().await;
        let prev = self.store.get(symbol)?;
        if prev.checked_at != before.checked_at {
            return Ok(());
        }
        let rev = self.provider.price_revision(symbol);
        let changed = rev.as_ref().is_some_and(|r| {
            prev.latest.as_ref().and_then(|o| o.price_revision.as_ref()) != Some(r)
        });
        if !force && !changed && !needs_check(&prev, day) {
            return Ok(());
        }
        let checked_at = Utc::now().to_rfc3339();
        let cached = self.provider.dividend_seed(symbol, day);
        let net = async {
            tokio::join!(self.provider.observation(symbol, day), async {
                if let Some(h) = cached.as_ref().filter(|h| h.basis.as_of >= day) {
                    return Ok(h.clone());
                }
                self.provider.dividends(symbol, day).await
            })
        };
        let (market, dividends) =
            tokio::time::timeout_at(deadline - Duration::from_millis(50), net)
                .await
                .unwrap_or_else(|_| {
                    (
                        Err(E::MarketData("本次收盘检查超时".into())),
                        Err(E::MarketData("分红检查超时".into())),
                    )
                });
        let div_failed = dividends.is_err();
        if let Err(error) = &dividends {
            tracing::warn!(symbol, %error, "public catalogue dividend check failed; retaining dated basis");
        }
        let (latest, refresh_failed) = match market {
            Ok(mut data) => {
                if let Some(h) = dividends.ok().or(cached) {
                    data.dividends = Some(h.events);
                    data.dividend_basis = Some(h.basis);
                    data.sources.extend(h.sources);
                }
                let obs = evaluate(&Default::default(), symbol, &data, day, checked_at.clone());
                let keep = prev
                    .latest
                    .as_ref()
                    .is_some_and(|old| old.observed_on > obs.observed_on);
                (if keep { prev.latest } else { Some(obs) }, div_failed)
            }
            Err(error) => {
                tracing::warn!(symbol, %error, "public catalogue price check failed; retaining dated result");
                (prev.latest, true)
            }
        };
        self.store.save(
            symbol,
            &CatalogSnapshot {
                latest,
                checked_at: Some(checked_at),
                checked_for: Some(day.to_string()),
                refresh_failed,
            },
        )
    }
}
fn needs_check(snap: &CatalogSnapshot, day: NaiveDate) -> bool {
    snap.refresh_failed
        || snap.latest.as_ref().is_some_and(|o| {
            o.trend_window_years != Some(crate::models::watch::trends::WINDOW_YEARS)
        })
        || snap.checked_for.as_deref() != Some(day.to_string().as_str())
        || snap.latest.as_ref().is_none_or(|o| {
            o.status == WatchStatus::Incomplete
                || (day.weekday().num_days_from_monday() < 5 && o.observed_on < day.to_string())
        })
}
#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::models::market::dividends::{DividendBasis, DividendHistory};
    use crate::models::market::{securities::SecuritySources, series::SecurityMarketData};
    struct Stub;
    impl WatchFactsReader for Stub {
        fn facts(&self, _: &[String], _: NaiveDate) -> crate::models::market::annuals::WatchFacts {
            Default::default()
        }
    }
    #[async_trait::async_trait]
    impl SecuritySourceProvider for Stub {
        async fn resolve(&self, q: &str) -> R<SecuritySources> {
            Ok(SecuritySources {
                symbol: q.into(),
                name: q.into(),
                sources: vec![],
                sources_checked_on: None,
            })
        }
    }
    #[async_trait::async_trait]
    impl SecurityMarketProvider for Stub {
        async fn observation(&self, _s: &str, _d: NaiveDate) -> R<SecurityMarketData> {
            Ok(crate::models::watch::tests::market_fixture().0)
        }
        async fn dividends(&self, _s: &str, day: NaiveDate) -> R<DividendHistory> {
            Ok(DividendHistory {
                basis: DividendBasis {
                    as_of: day,
                    fetched_at: Utc::now().to_rfc3339(),
                },
                events: vec![],
                sources: vec![],
            })
        }
    }
    pub(crate) fn fixture_service() -> Arc<WatchCatalogService> {
        let s = Arc::new(Stub);
        Arc::new(WatchCatalogService::new(
            Arc::new(PublicWatch::test()),
            s.clone(),
            s.clone(),
            s,
        ))
    }
    #[tokio::test]
    async fn catalog_service_lists_board_and_resolves_companies() {
        let svc = fixture_service();
        assert!(!svc.board().unwrap().catalog.industries.is_empty());
        assert_eq!(svc.resolve("600900.SS").await.unwrap().symbol, "600900.SS");
    }
}
