//! Portfolio workflows coordinate repositories and replaceable market providers.
use super::{fx, prices};
use crate::models::fx::{FxBook, FxOverrideInput};
use crate::models::market::quotes::{FxRateQuery, SecurityPriceQuery, SecurityPriceQuote};
use crate::models::portfolio::{HoldingInput, Snapshot};
use crate::ports::market::{FxRateProvider, SecurityPriceProvider};
use crate::ports::user_account::{PortfolioAccount, PortfolioState};
use crate::AppResult;
use std::sync::Arc;
st! { pub(crate) struct MarketServices { fx: Arc<dyn FxRateProvider>, prices: Arc<dyn SecurityPriceProvider> } }
impl MarketServices {
    pub fn new(fx: Arc<dyn FxRateProvider>, prices: Arc<dyn SecurityPriceProvider>) -> Self {
        Self { fx, prices }
    }
    pub fn for_account<'a, A: PortfolioAccount>(&'a self, db: &'a A) -> PortfolioService<'a, A> {
        PortfolioService { db, market: self }
    }
}
pub(crate) struct PortfolioService<'a, A: PortfolioAccount> {
    db: &'a A,
    market: &'a MarketServices,
}
impl<A: PortfolioAccount> PortfolioService<'_, A> {
    pub async fn refresh_fx(&self, force: bool) -> AppResult<FxBook> {
        fx::refresh(self.db, self.market.fx.as_ref(), force).await
    }
    pub async fn refresh_prices(&self) -> AppResult<prices::RefreshResult> {
        prices::refresh(self.db, self.market.prices.as_ref()).await
    }
    pub async fn refresh_closing_prices(&self) -> AppResult<prices::RefreshResult> {
        prices::refresh_after_close(self.db, self.market.prices.as_ref(), chrono::Utc::now()).await
    }
    pub async fn fx_quote(
        &self,
        query: &FxRateQuery,
    ) -> AppResult<crate::models::market::quotes::FxRateQuote> {
        fx::historical_quote(self.db, self.market.fx.as_ref(), query).await
    }
    pub fn snapshot(&self) -> AppResult<Snapshot> {
        prices::apply_cached(self.db, self.market.prices.as_ref())
    }
    /// The caller holds one account lock; only the frozen provider query runs unlocked.
    pub async fn preview_security_quote(
        &self,
        query: &SecurityPriceQuery,
    ) -> AppResult<SecurityPriceQuote> {
        let started = std::time::Instant::now();
        let result = self
            .db
            .without_account_lock(self.market.prices.quote(query))
            .await?;
        tracing::debug!(target: "mario::timing", stage = "supplier", kind = "security", elapsed_us = started.elapsed().as_micros() as u64, success = result.is_ok());
        result
    }
    pub async fn verify_valuation(
        &self,
        id: &str,
        input: crate::models::portfolio::VerifiedHoldingValuationInput,
    ) -> AppResult<Snapshot> {
        let revision = self.db.revision()?;
        let snapshot = self.db.snapshot()?;
        reject!(
            snapshot.option_contracts.contains_key(id),
            "请通过期权报价入口核对每单位权利金"
        );
        let query = SecurityPriceQuery {
            action_from: snapshot
                .holding_trades
                .iter()
                .filter(|t| t.holding_id == id)
                .map(|t| t.occurred_on.clone())
                .min(),
            symbol: input.symbol,
            on_date: input.on_date,
        };
        let quote = self.preview_security_quote(&query).await?;
        self.db.require_revision(&revision)?;
        self.db
            .apply_verified_holding_valuation(id, input.quantity, &quote)
    }
    pub async fn save_fx_override(&self, input: &FxOverrideInput) -> AppResult<FxBook> {
        self.db.set_fx_override(input)?;
        self.refresh_fx(false).await
    }
    pub async fn save_holding(&self, id: Option<&str>, input: HoldingInput) -> AppResult<Snapshot> {
        let option_holding = if let Some(id) = id {
            let snapshot = self.db.snapshot()?;
            reject!(
                !snapshot.holdings.iter().any(|h| h.id == id),
                "找不到要更新的资产"
            );
            snapshot.option_contracts.contains_key(id)
        } else {
            false
        };
        reject!(
            input.asset_class == "期权" || option_holding,
            "期权资料请通过股票详情中的期权入口管理"
        );
        reject!(
            id.is_none() && input.asset_class != "现金",
            "新增投资持仓请通过记录交易完成"
        );
        self.refresh_fx(false).await?;
        let revision = self.db.revision()?;
        let input = self
            .db
            .without_account_lock(prices::complete_input(input, self.market.prices.as_ref()))
            .await??;
        self.db.require_revision(&revision)?;
        if let Some(id) = id {
            self.db.update_holding(id, &input)?;
        } else {
            self.db.add_holding(&input)?;
        }
        self.snapshot()
    }
    pub async fn ensure_daily(
        &self,
        input: &crate::models::daily::EnsureInput,
    ) -> AppResult<crate::models::daily::DailyHistory> {
        self.db.ensure_daily(input)?;
        self.db
            .daily_history(&crate::models::daily::HistoryQuery::default())
    }
}
fn stale_dividend_refreshes(
) -> &'static std::sync::Mutex<std::collections::HashSet<(String, chrono::NaiveDate)>> {
    static INFLIGHT: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashSet<(String, chrono::NaiveDate)>>,
    > = std::sync::OnceLock::new();
    INFLIGHT.get_or_init(|| std::sync::Mutex::new(std::collections::HashSet::new()))
}
fn spawn_background_dividend_refresh(
    provider: Arc<dyn crate::ports::market::SecurityMarketProvider>,
    symbol: String,
    day: chrono::NaiveDate,
) {
    let key = (symbol.clone(), day);
    if !stale_dividend_refreshes()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert(key.clone())
    {
        return;
    }
    tokio::spawn(async move {
        match tokio::time::timeout(
            std::time::Duration::from_secs(15),
            provider.dividends(&symbol, day),
        )
        .await
        {
            Ok(Ok(_)) => {}
            Ok(Err(error)) => {
                tracing::warn!(symbol, %error, "background holding dividend refresh failed");
            }
            Err(_) => {
                tracing::warn!(symbol, "background holding dividend refresh timed out");
            }
        }
        stale_dividend_refreshes()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&key);
    });
}
/// Today's public ex-dividend history per A-share holding.
/// Holdings with a persisted historical seed return immediately from cache and refresh
/// stale seeds asynchronously in the background without blocking page navigation.
pub(crate) async fn dividend_income(
    db: &impl PortfolioAccount,
    provider: Arc<dyn crate::ports::market::SecurityMarketProvider>,
) -> AppResult<crate::models::accounting::DividendIncome> {
    let today = super::dividend_calendar::today();
    let snapshot = db.snapshot()?;
    let symbols = snapshot
        .holdings
        .iter()
        .filter(|h| crate::models::accounting::has_public_dividends(h))
        .map(|h| h.symbol.clone())
        .collect::<std::collections::BTreeSet<_>>();
    let symbol_list: Vec<String> = symbols.iter().cloned().collect();
    let mut seeds = provider.dividend_seeds(&symbol_list, today);
    let mut histories = std::collections::BTreeMap::new();
    let mut missing_tasks = tokio::task::JoinSet::new();
    for symbol in symbols {
        if let Some(seed) = seeds.remove(&symbol) {
            if seed.basis.as_of < today {
                spawn_background_dividend_refresh(provider.clone(), symbol.clone(), today);
            }
            histories.insert(symbol, seed);
            continue;
        }
        let provider = provider.clone();
        missing_tasks.spawn(async move {
            let history = match tokio::time::timeout(
                std::time::Duration::from_secs(15),
                provider.dividends(&symbol, today),
            )
            .await
            {
                Ok(Ok(history)) => Some(history),
                Ok(Err(error)) => {
                    tracing::warn!(symbol, %error, "holding dividend history refresh failed");
                    None
                }
                Err(_) => {
                    tracing::warn!(symbol, "holding dividend history refresh timed out");
                    None
                }
            };
            (symbol, history)
        });
    }
    while let Some(joined) = missing_tasks.join_next().await {
        let (symbol, history) = joined.map_err(|e| crate::AppError::MarketData(e.to_string()))?;
        if let Some(history) = history {
            histories.insert(symbol, history);
        }
    }
    db.trailing_dividends_for_snapshot(&snapshot, &histories, today)
}
/// Allocation joins account holdings with the public catalogue's industries.
pub(crate) fn allocation(
    db: &impl PortfolioState,
    catalog: &super::watch_catalog::WatchCatalogService,
) -> AppResult<crate::models::accounting::Allocation> {
    let snapshot = db.snapshot()?;
    let accounting = snapshot
        .accounting
        .as_ref()
        .ok_or_else(|| crate::AppError::Validation("缺少精确会计数据".into()))?;
    let industries = catalog.industries()?;
    crate::models::accounting::allocation(
        &snapshot.holdings,
        accounting,
        &snapshot.profile.base_currency,
        &industries,
    )
}
