//! User capability adapters preserve the existing account transactions and revision checks.
use super::settings::user::UserSetting;
use crate::db::Database;
use crate::models::accounting::DividendIncome;
use crate::models::daily::{DailyHistory, EnsureInput, HistoryQuery};
use crate::models::fx::{FxBook, FxOverrideInput};
use crate::models::market::dividends::DividendHistory;
use crate::models::market::quotes::{FxRateQuote, SecurityPriceQuote};
use crate::models::portfolio::{HoldingInput, Snapshot};
use crate::models::watch::{Observation, WatchBoard, WatchEntry};
use crate::ports::user_account::WatchAccount;
use crate::ports::user_account::{FxAccount, PortfolioAccount, PortfolioState, ValuationAccount};
use crate::AppResult;
use chrono::NaiveDate;
use std::collections::BTreeMap;
impl PortfolioState for Database {
    fwd! { Database;
        fn snapshot(&self) -> AppResult<Snapshot>;
        fn base_currency(&self) -> AppResult<String>;
        fn revision(&self) -> AppResult<String>;
        fn require_revision(&self, expected: &str) -> AppResult<()>;
    }
}
impl FxAccount for Database {
    fwd! { Database;
        fn fx_book(&self, base: &str) -> AppResult<FxBook>;
        fn save_fx_book(&self, book: &FxBook) -> AppResult<()>;
    }
    fn cached_fx_quote(
        &self,
        from: &str,
        to: &str,
        on_date: &str,
    ) -> AppResult<Option<FxRateQuote>> {
        self.user_setting(UserSetting::FxQuote { from, to, on_date })?
            .map(|s| Ok(serde_json::from_str(&s)?))
            .transpose()
    }
}
impl ValuationAccount for Database {
    fwd! { Database;
        fn register_corporate_actions(&self, id: &str, quote: &SecurityPriceQuote) -> AppResult<bool>;
        fn check_or_register_corporate_actions(&self, snapshot: &Snapshot, id: &str, quote: &SecurityPriceQuote) -> AppResult<bool>;
        fn apply_verified_holding_valuation(&self, id: &str, quantity: f64, quote: &SecurityPriceQuote) -> AppResult<Snapshot>;
    }
}
impl PortfolioAccount for Database {
    fwd! { Database;
        fn set_fx_override(&self, input: &FxOverrideInput) -> AppResult<FxBook>;
        fn add_holding(&self, input: &HoldingInput) -> AppResult<Snapshot>;
        fn update_holding(&self, id: &str, input: &HoldingInput) -> AppResult<Snapshot>;
        fn ensure_daily(&self, input: &EnsureInput) -> AppResult<DailyHistory>;
        fn daily_history(&self, query: &HistoryQuery) -> AppResult<DailyHistory>;
        fn trailing_dividends(&self, histories: &BTreeMap<String, DividendHistory>, today: NaiveDate) -> AppResult<DividendIncome>;
    }
    fn trailing_dividends_for_snapshot(
        &self,
        snapshot: &Snapshot,
        histories: &BTreeMap<String, DividendHistory>,
        today: NaiveDate,
    ) -> AppResult<DividendIncome> {
        Database::trailing_dividends_for_snapshot(snapshot, histories, today)
    }
}
impl WatchAccount for Database {
    fwd! { Database;
        fn watch_board(&self, today: NaiveDate) -> AppResult<WatchBoard>;
        fn watch_dividends(&self, symbol: &str) -> AppResult<Option<DividendHistory>>;
        fn watch_dividends_all(&self) -> AppResult<BTreeMap<String, DividendHistory>>;
        fn save_watch_observation(&self, expected: &WatchEntry, result: Option<&Observation>, checked_at: &str, checked_for: NaiveDate, dividends: Option<&DividendHistory>) -> AppResult<()>;
    }
}
