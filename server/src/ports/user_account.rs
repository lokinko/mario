//! User-owned account capabilities. No AI state, credentials, SQL or arbitrary settings.
use super::account::AccountSession;
use crate::models::accounting::DividendIncome;
use crate::models::market::{dividends::DividendHistory as Div, quotes as mq};
use crate::models::{daily as dm, fx as fm, portfolio as pm, watch as wm};
use crate::AppResult as R;
use chrono::NaiveDate;
use std::collections::BTreeMap;
type S = pm::Snapshot;
pub(crate) trait PortfolioState: AccountSession {
    fn snapshot(&self) -> R<S>;
    fn base_currency(&self) -> R<String> {
        Ok(self.snapshot()?.profile.base_currency)
    }
    fn revision(&self) -> R<String>;
    fn require_revision(&self, expected: &str) -> R<()>;
}
pub(crate) trait FxAccount: PortfolioState {
    fn fx_book(&self, base: &str) -> R<fm::FxBook>;
    fn cached_fx_quote(&self, f: &str, t: &str, d: &str) -> R<Option<mq::FxRateQuote>>;
    fn save_fx_book(&self, book: &fm::FxBook) -> R<()>;
}
pub(crate) trait ValuationAccount: PortfolioState {
    fn register_corporate_actions(&self, id: &str, q: &mq::SecurityPriceQuote) -> R<bool>;
    fn check_or_register_corporate_actions(
        &self,
        _s: &S,
        id: &str,
        q: &mq::SecurityPriceQuote,
    ) -> R<bool> {
        self.register_corporate_actions(id, q)
    }
    fn apply_verified_holding_valuation(
        &self,
        id: &str,
        qty: f64,
        q: &mq::SecurityPriceQuote,
    ) -> R<S>;
}
pub(crate) trait PortfolioAccount: FxAccount + ValuationAccount {
    fn set_fx_override(&self, i: &fm::FxOverrideInput) -> R<fm::FxBook>;
    fn add_holding(&self, i: &pm::HoldingInput) -> R<S>;
    fn update_holding(&self, id: &str, i: &pm::HoldingInput) -> R<S>;
    fn ensure_daily(&self, i: &dm::EnsureInput) -> R<dm::DailyHistory>;
    fn daily_history(&self, q: &dm::HistoryQuery) -> R<dm::DailyHistory>;
    fn trailing_dividends(&self, hs: &BTreeMap<String, Div>, d: NaiveDate) -> R<DividendIncome>;
    fn trailing_dividends_for_snapshot(
        &self,
        _snapshot: &S,
        hs: &BTreeMap<String, Div>,
        d: NaiveDate,
    ) -> R<DividendIncome> {
        self.trailing_dividends(hs, d)
    }
}
pub(crate) trait WatchAccount: AccountSession {
    fn watch_board(&self, d: NaiveDate) -> R<wm::WatchBoard>;
    fn watch_dividends(&self, s: &str) -> R<Option<Div>>;
    fn watch_dividends_all(&self) -> R<BTreeMap<String, Div>> {
        Ok(BTreeMap::new())
    }
    fn save_watch_observation(
        &self,
        e: &wm::WatchEntry,
        r: Option<&wm::Observation>,
        at: &str,
        d: NaiveDate,
        div: Option<&Div>,
    ) -> R<()>;
}
