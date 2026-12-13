//! Published yearly facts. Missing observations remain distinct from a reported zero.
use super::dividends::DividendHistory;
use chrono::NaiveDate;
use std::collections::BTreeMap;

dto! {
    pub struct AnnualReport {
        pub period: NaiveDate,
        pub disclosed_on: NaiveDate,
        pub adjusted_profit: Option<String>,
        pub weighted_roe: Option<String>,
    }
    pub struct AnnualHistory {
        pub reports: Vec<AnnualReport>,
        pub source: String,
        pub fetched_at: String,
    }
}

#[derive(Default)]
pub struct AnnualSnapshot {
    pub history: Option<AnnualHistory>,
    pub failed: bool,
}

#[derive(Default)]
pub struct WatchFacts {
    pub reference_day: Option<NaiveDate>,
    pub annuals: BTreeMap<String, AnnualSnapshot>,
    pub dividends: BTreeMap<String, DividendHistory>,
}
