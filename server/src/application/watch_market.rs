//! Public dividend lookup shared by all accounts; source I/O stays behind the market port.
use crate::models::market::{dividends::DividendHistory, series::SecurityMarketData};
use crate::ports::market::{SecurityHistoryProvider, SecurityMarketProvider};
use crate::{db::PublicDividends, AppError, AppResult};
use chrono::NaiveDate;
use std::collections::BTreeMap;
use std::sync::{Arc, Weak};
use std::time::Duration;
use tokio::{sync::Mutex, time::Instant};
const FAILURE_RETRY: Duration = Duration::from_secs(60);
st! { pub(crate) struct SharedWatchProvider { source: Arc<dyn SecurityMarketProvider>, store: Arc<PublicDividends>, prices: Arc<dyn SecurityHistoryProvider>, locks: Mutex<BTreeMap<String, Weak<Mutex<()>>>>, failures: Mutex<BTreeMap<(String, NaiveDate), Instant>> } }
impl SharedWatchProvider {
    pub fn new(
        source: Arc<dyn SecurityMarketProvider>,
        store: Arc<PublicDividends>,
        prices: Arc<dyn SecurityHistoryProvider>,
    ) -> Self {
        Self {
            source,
            store,
            prices,
            locks: Mutex::new(BTreeMap::new()),
            failures: Mutex::new(BTreeMap::new()),
        }
    }
    async fn symbol_lock(&self, symbol: &str) -> Arc<Mutex<()>> {
        let mut locks = self.locks.lock().await;
        locks.retain(|_, lock| lock.strong_count() > 0);
        if let Some(lock) = locks.get(symbol).and_then(Weak::upgrade) {
            return lock;
        }
        let lock = Arc::new(Mutex::new(()));
        locks.insert(symbol.into(), Arc::downgrade(&lock));
        lock
    }
}
#[async_trait::async_trait]
impl SecurityMarketProvider for SharedWatchProvider {
    fn price_revision(&self, symbol: &str) -> Option<String> {
        self.prices.cached_revision(symbol).unwrap_or_else(|error| {
            tracing::warn!(symbol,%error,"public price revision read failed");
            None
        })
    }
    fn dividend_seed(&self, symbol: &str, day: NaiveDate) -> Option<DividendHistory> {
        match self.store.get(symbol) {
            Ok(history) => history.filter(|h| h.basis.as_of <= day),
            Err(error) => {
                tracing::warn!(symbol, %error, "public dividend lookup failed");
                None
            }
        }
    }
    fn dividend_seeds(
        &self,
        symbols: &[String],
        day: NaiveDate,
    ) -> BTreeMap<String, DividendHistory> {
        match self.store.get_many(symbols) {
            Ok(histories) => histories
                .into_iter()
                .filter(|(_, history)| history.basis.as_of <= day)
                .collect(),
            Err(error) => {
                tracing::warn!(%error, "public dividend batch lookup failed");
                BTreeMap::new()
            }
        }
    }
    async fn dividends(&self, symbol: &str, day: NaiveDate) -> AppResult<DividendHistory> {
        let lock = self.symbol_lock(symbol).await;
        let _guard = lock.lock().await;
        if let Some(history) = self.store.get(symbol)?.filter(|h| h.basis.as_of == day) {
            return Ok(history);
        }
        let key = (symbol.to_owned(), day);
        {
            let mut failures = self.failures.lock().await;
            failures.retain(|_, time| time.elapsed() < FAILURE_RETRY);
            if failures.contains_key(&key) {
                return Err(AppError::MarketData(
                    "分红来源暂不可用，请稍后重新检查".into(),
                ));
            }
        }
        let result = self.source.dividends(symbol, day).await;
        match result {
            Ok(history) => {
                if history.basis.as_of != day {
                    return Err(AppError::MarketData("分红来源覆盖日期与请求不符".into()));
                }
                self.store.save(symbol, &history)?;
                Ok(history)
            }
            Err(error) => {
                self.failures.lock().await.insert(key, Instant::now());
                Err(error)
            }
        }
    }
    async fn observation(&self, symbol: &str, day: NaiveDate) -> AppResult<SecurityMarketData> {
        let history = self.prices.history(symbol, day).await?;
        let calendar = self.prices.history("000001.SS", day).await?;
        history_market(&history, &calendar, day)
    }
    async fn invalidate(&self) {
        self.failures.lock().await.clear();
        self.source.invalidate().await;
    }
}
fn history_market(
    history: &crate::models::market::history::PriceHistory,
    calendar: &crate::models::market::history::PriceHistory,
    through: NaiveDate,
) -> AppResult<SecurityMarketData> {
    use rust_decimal::{prelude::ToPrimitive, Decimal};
    history.validate()?;
    calendar.validate()?;
    let number = |p: &Option<String>| -> AppResult<Option<f64>> {
        p.as_deref()
            .map(|p| {
                Decimal::from_str_exact(p)
                    .or_else(|_| Decimal::from_scientific(p))
                    .map_err(|_| AppError::MarketData("公共价格精度无效".into()))?
                    .to_f64()
                    .ok_or_else(|| AppError::MarketData("公共价格超出范围".into()))
            })
            .transpose()
    };
    let bars = history
        .bars
        .iter()
        .filter(|b| b.day <= through)
        .map(|b| {
            Ok(crate::models::market::series::PriceBar {
                day: b.day,
                close: number(&b.raw_close)?,
                adjusted_close: number(&b.adjusted_close)?,
            })
        })
        .collect::<AppResult<_>>()?;
    Ok(SecurityMarketData {
        price_revision: Some(history.revision()?),
        bars,
        calendar: calendar
            .bars
            .iter()
            .filter(|b| b.day <= through && b.raw_close.is_some())
            .map(|b| b.day)
            .collect(),
        dividends: None,
        dividend_basis: None,
        sources: vec![
            history.raw_source_url.clone(),
            history.adjusted_source_url.clone(),
            calendar.raw_source_url.clone(),
        ],
    })
}
