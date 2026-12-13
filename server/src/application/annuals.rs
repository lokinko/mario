//! Dated public inputs shared by all readers, without account data or screening rules.
use crate::db::{PublicAnnuals, PublicDividends, PublicPrices};
use crate::models::market::{annuals::WatchFacts, close, is_a_share_stock};
use crate::ports::market::{AnnualProvider, WatchFactsReader};
use crate::AppResult;
use chrono::{NaiveDate, Utc};
use std::{sync::Arc, time::Duration};

pub(crate) struct AnnualService {
    annuals: Arc<PublicAnnuals>,
    source: Arc<dyn AnnualProvider>,
    dividends: Arc<PublicDividends>,
    prices: Arc<PublicPrices>,
}
impl AnnualService {
    pub fn new(
        annuals: Arc<PublicAnnuals>,
        source: Arc<dyn AnnualProvider>,
        dividends: Arc<PublicDividends>,
        prices: Arc<PublicPrices>,
    ) -> Self {
        Self {
            annuals,
            source,
            dividends,
            prices,
        }
    }

    // One paced worker per process. The shared claim also deduplicates replicas.
    pub async fn refresh(&self, symbols: &[String]) -> AppResult<()> {
        for symbol in symbols.iter().filter(|s| is_a_share_stock(s)) {
            let now = Utc::now().timestamp();
            if !self.annuals.claim(symbol, now)? {
                continue;
            }
            let result = self.source.annuals(symbol).await;
            if let Err(error) = &result {
                tracing::warn!(symbol, %error, "annual report refresh failed, retaining previous data");
            }
            self.annuals.finish(symbol, now, result.as_ref().ok())?;
            tokio::time::sleep(Duration::from_millis(800)).await;
        }
        Ok(())
    }
    fn reference_day(&self, through: NaiveDate) -> AppResult<Option<NaiveDate>> {
        const INDEX: &str = "000001.SS";
        let target = close::completed_day(INDEX, through, Utc::now());
        let Some(latest) = self.prices.latest_quote(INDEX)? else {
            return Ok(None);
        };
        if latest.completed_through < target {
            return Ok(None);
        }
        if latest.latest_day <= target {
            return Ok(Some(latest.latest_day));
        }
        // After market close but before the observation cutoff the latest bar is not yet eligible.
        Ok(self
            .prices
            .state(INDEX)?
            .and_then(|s| s.history)
            .and_then(|h| {
                h.bars
                    .iter()
                    .rev()
                    .find(|b| b.day <= target && b.raw_close.is_some())
                    .map(|b| b.day)
            }))
    }
}
impl WatchFactsReader for AnnualService {
    fn facts(&self, symbols: &[String], through: NaiveDate) -> WatchFacts {
        WatchFacts {
            annuals: self.annuals.snapshots(symbols).unwrap_or_else(|e| {
                tracing::warn!(%e, "annual cache read failed");
                Default::default()
            }),
            dividends: self.dividends.get_many(symbols).unwrap_or_else(|e| {
                tracing::warn!(%e, "dividend cache read failed");
                Default::default()
            }),
            reference_day: self.reference_day(through).unwrap_or_else(|e| {
                tracing::warn!(%e, "market calendar read failed");
                None
            }),
        }
    }
}
