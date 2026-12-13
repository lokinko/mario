use crate::models::market::series as mser;
use crate::models::market::{announcements as ma, dividend_plans as mdp, dividends as md};
use crate::models::market::{history as mh, monitor as mm, quotes as mq, securities as ms};
use crate::AppResult as R;
use async_trait::async_trait;
use chrono::NaiveDate;
#[async_trait]
pub(crate) trait SecurityHistoryProvider: Send + Sync {
    fn cached_revision(&self, _s: &str) -> R<Option<String>> {
        Ok(None)
    }
    async fn history(&self, s: &str, through: NaiveDate) -> R<mh::PriceHistory>;
}
#[async_trait]
pub(crate) trait PriceUniverseProvider: Send + Sync {
    async fn constituents(&self) -> R<mm::PriceUniverse>;
}
#[async_trait]
pub(crate) trait FxRateProvider: Send + Sync {
    async fn quote(&self, q: &mq::FxRateQuery) -> R<mq::FxRateQuote>;
    async fn invalidate(&self) {}
}
#[async_trait]
pub(crate) trait SecurityPriceProvider: Send + Sync {
    fn cached_quote(&self, _q: &mq::SecurityPriceQuery) -> R<Option<mq::SecurityPriceQuote>> {
        Ok(None)
    }
    async fn quote(&self, q: &mq::SecurityPriceQuery) -> R<mq::SecurityPriceQuote>;
}
#[async_trait]
pub(crate) trait SecurityMarketProvider: Send + Sync {
    fn price_revision(&self, _s: &str) -> Option<String> {
        None
    }
    fn dividend_seed(&self, _s: &str, _d: NaiveDate) -> Option<md::DividendHistory> {
        None
    }
    /// Batch lookup of latest dated public histories without network I/O.
    fn dividend_seeds(
        &self,
        symbols: &[String],
        day: NaiveDate,
    ) -> std::collections::BTreeMap<String, md::DividendHistory> {
        symbols
            .iter()
            .filter_map(|s| self.dividend_seed(s, day).map(|h| (s.clone(), h)))
            .collect()
    }
    async fn dividends(&self, s: &str, d: NaiveDate) -> R<md::DividendHistory>;
    async fn invalidate(&self) {}
    async fn observation(&self, _s: &str, _d: NaiveDate) -> R<mser::SecurityMarketData> {
        Err(crate::AppError::MarketData(
            "观察行情统一从公共价格仓储读取".into(),
        ))
    }
}
#[async_trait]
pub(crate) trait SecuritySourceProvider: Send + Sync {
    async fn resolve(&self, q: &str) -> R<ms::SecuritySources>;
}
pub(crate) trait DividendPlanReader: Send + Sync {
    fn snapshot(&self, s: &str) -> R<mdp::PlanSnapshot>;
    fn snapshots(
        &self,
        symbols: &[String],
    ) -> R<std::collections::BTreeMap<String, mdp::PlanSnapshot>> {
        symbols
            .iter()
            .map(|s| Ok((s.clone(), self.snapshot(s)?)))
            .collect()
    }
}
#[async_trait]
pub(crate) trait DividendPlanProvider: Send + Sync {
    async fn dividend_plans(&self, s: &str, d: NaiveDate) -> R<Vec<mdp::DividendPlan>>;
}
pub(crate) trait AnnouncementReader: Send + Sync {
    fn snapshot(&self, s: &str) -> R<ma::AnnouncementSnapshot>;
}
#[async_trait]
pub(crate) trait AnnouncementProvider: Send + Sync {
    async fn announcements(
        &self,
        s: &str,
        f: NaiveDate,
        t: NaiveDate,
    ) -> R<Vec<ma::OfficialAnnouncement>>;
}

#[async_trait]
pub(crate) trait AnnualProvider: Send + Sync {
    async fn annuals(&self, symbol: &str) -> R<crate::models::market::annuals::AnnualHistory>;
}

/// Cache-only public reads. Callers never receive an acquisition or account capability.
pub(crate) trait WatchFactsReader: Send + Sync {
    fn facts(
        &self,
        symbols: &[String],
        through: NaiveDate,
    ) -> crate::models::market::annuals::WatchFacts;
}
