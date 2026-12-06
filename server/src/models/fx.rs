//! User-owned FX choices and account projection; public quotes remain market contracts.
use super::market::quotes::FxRateQuote;
use std::collections::BTreeMap;
dto! {
    pub struct ManualRate { #[serde(default)] pub exact_rate: Option<String>, pub rate: f64, pub observed_on: String }
    #[derive(Default)] pub struct FxBook { pub base_currency: String, pub checked_at: i64, pub requested_on: String, pub quotes: Vec<FxRateQuote>, pub manual: BTreeMap<String, ManualRate>, pub error: String }
    #[serde(deny_unknown_fields)] pub struct FxOverrideInput { #[serde(default)] pub exact_rate: Option<String>, pub currency: String, pub rate: Option<f64> }
}
