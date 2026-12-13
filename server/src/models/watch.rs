//! Buy-watch contracts and deterministic calculations. No account or network access.
pub(crate) mod calendar;
pub(crate) mod catalog;
pub(crate) mod grid;
pub(crate) mod rules;
pub(crate) mod screen;
pub(crate) mod trends;
use crate::models::market::dividends::{trailing_dividends, DividendBasis, DividendEvent};
use crate::{models::market::series::SecurityMarketData, AppError, AppResult};
use chrono::{Datelike, NaiveDate};
use rules::WatchRules;
use rust_decimal::{prelude::ToPrimitive, Decimal};
use std::collections::BTreeMap;
pub const MIN_YIELD_PCT: f64 = 5.0;
pub const BAND_DISTANCE_PCT: f64 = 2.0;
pub const MAX_WATCHES: usize = 50;
se! {
    #[derive(Default)] pub enum BandReference { #[default] Lower, Middle, Upper }
    pub enum WatchStatus { Attention, Waiting, Incomplete }
    pub enum WatchIssue { PriceUnavailable, DailyHistoryIncomplete, WeeklyHistoryIncomplete, DividendUnavailable, NonPositiveBand }
}
dto! {
    #[derive(PartialEq)] #[serde(deny_unknown_fields)] pub struct WatchInput { pub symbol: String, pub name: String, #[serde(default)] pub thesis: String }
    #[derive(PartialEq)] pub struct WatchEntry { #[serde(flatten)] pub input: WatchInput, pub created_at: String, #[serde(default)] pub pinned: bool, #[serde(default, skip_serializing_if = "Option::is_none")] pub grid_plan: Option<grid::GridPlan> }
    #[derive(PartialEq)] pub struct Band { pub lower: f64, pub middle: f64, pub upper: f64, pub distance_pct: Option<f64>, #[serde(default)] pub reference: BandReference, #[serde(default)] pub matches_rule: bool }
    #[derive(PartialEq)] pub struct Observation { #[serde(default)] pub rules: WatchRules, #[serde(default)] pub yield_matches_rule: Option<bool>, pub symbol: String, pub observed_on: String, pub checked_at: String, pub price: Option<f64>, pub dividend_per_share: Option<String>, pub yield_pct: Option<f64>, pub daily: Option<Band>, pub weekly: Option<Band>, pub status: WatchStatus, pub issues: Vec<WatchIssue>, pub sources: Vec<String>, pub dividend_events: Vec<DividendEvent>, #[serde(default)] pub dividend_basis: Option<DividendBasis>, #[serde(default, skip_serializing_if = "Option::is_none")] pub dividend_history: Option<DividendWindow>, #[serde(default, skip_serializing_if = "Option::is_none")] pub trends: Option<Vec<trends::TrendPoint>>, #[serde(default, skip_serializing_if = "Option::is_none")] pub trend_window_years: Option<u32>, #[serde(default, skip_serializing_if = "Option::is_none")] pub price_revision: Option<String> }
    #[derive(PartialEq)] #[serde(deny_unknown_fields)] pub struct DividendWindow { pub start: NaiveDate, pub end: NaiveDate, pub events: Vec<DividendEvent> }
}
sdto! {
    pub struct WatchRow { pub screen: Option<screen::Screen>, pub previous_close: Option<screen::PreviousClose>, pub entry: WatchEntry, pub latest: Option<Observation>, pub dividend_prices: Vec<DividendPrice>, pub grid_projection: Option<grid::GridProjection>, pub alert: bool, pub checked_at: Option<String>, pub checked_for: Option<String>, pub refresh_failed: bool }
    pub struct DividendPrice { pub yield_pct: f64, pub price: String, pub reached: Option<bool>, pub change_pct: Option<f64> }
    pub struct WatchBoard { pub default_rules: WatchRules, pub rows: Vec<WatchRow>, pub week_start: String, pub week_end: String, pub weekly: Vec<Observation>, pub rules: WatchRules }
}
impl WatchInput {
    pub fn normalize(mut self) -> AppResult<Self> {
        let invalid = || {
            AppError::Validation(
                "请填写沪深 A 股代码（如 600036.SS）、公司名称和不超过 2000 字的关注理由".into(),
            )
        };
        let (symbol, name) =
            crate::models::market::securities::normalize_a_share_identity(&self.symbol, &self.name)
                .map_err(|_| invalid())?;
        self.symbol = symbol;
        self.name = name;
        self.thesis = self.thesis.trim().into();
        if self.thesis.chars().count() > 2000 {
            return Err(invalid());
        }
        Ok(self)
    }
}
fn positive_ttm_dividend(observation: &Observation) -> Option<Decimal> {
    if observation
        .dividend_basis
        .as_ref()
        .is_some_and(|basis| basis.as_of.to_string().as_str() < observation.observed_on.as_str())
    {
        return None;
    }
    observation
        .dividend_per_share
        .as_deref()
        .and_then(|v| Decimal::from_str_exact(v).ok())
        .filter(|v| *v > Decimal::ZERO)
}
/// Read projection only: historical observations and backup payloads stay unchanged.
pub fn dividend_prices(observation: Option<&Observation>) -> Vec<DividendPrice> {
    let Some((observation, dividend)) =
        observation.and_then(|o| positive_ttm_dividend(o).map(|d| (o, d)))
    else {
        return vec![];
    };
    let current = observation
        .price
        .filter(|p| p.is_finite() && *p > 0.0)
        .and_then(|p| Decimal::from_str_exact(&p.to_string()).ok());
    let mut levels = vec![400, 500, 600, 700, observation.rules.min_yield_bps];
    levels.sort_unstable();
    levels.dedup();
    levels
        .into_iter()
        .filter_map(|yield_bps| {
            let yield_pct = Decimal::new(yield_bps.into(), 2);
            let price = dividend
                .checked_mul(Decimal::ONE_HUNDRED)?
                .checked_div(yield_pct)?
                .round_dp_with_strategy(2, rust_decimal::RoundingStrategy::ToNegativeInfinity);
            let change_pct = current.and_then(|p| {
                price
                    .checked_div(p)?
                    .checked_sub(Decimal::ONE)?
                    .checked_mul(Decimal::ONE_HUNDRED)?
                    .to_f64()
            });
            Some(DividendPrice {
                yield_pct: yield_bps as f64 / 100.0,
                price: format!("{price:.2}"),
                reached: current.and_then(|p| {
                    Some(dividend.checked_mul(Decimal::ONE_HUNDRED)? >= p.checked_mul(yield_pct)?)
                }),
                change_pct,
            })
        })
        .collect()
}
fn band(values: &[Option<f64>], price: f64) -> Option<Band> {
    if values.len() < 20 {
        return None;
    }
    let values: Vec<f64> = values[values.len() - 20..]
        .iter()
        .copied()
        .collect::<Option<_>>()?;
    if !values.iter().all(|v| v.is_finite() && *v > 0.0) {
        return None;
    }
    let middle = values.iter().sum::<f64>() / 20.0;
    let deviation = (values.iter().map(|v| (v - middle).powi(2)).sum::<f64>() / 20.0).sqrt();
    let lower = middle - 2.0 * deviation;
    let mut result = Band {
        lower,
        middle,
        upper: middle + 2.0 * deviation,
        distance_pct: None,
        reference: BandReference::Lower,
        matches_rule: false,
    };
    result.apply_rule(price, &WatchRules::default().daily);
    Some(result)
}
impl Observation {
    /// Reuse the exact same rules for live inputs and migration of saved indicator facts.
    pub(crate) fn apply_rules(&mut self, rules: &WatchRules) {
        self.rules = *rules;
        for (band, rule) in [
            (&mut self.daily, &rules.daily),
            (&mut self.weekly, &rules.weekly),
        ] {
            if let (Some(band), Some(price)) = (band.as_mut(), self.price) {
                band.apply_rule(price, rule);
            }
        }
        self.issues
            .retain(|issue| *issue != WatchIssue::NonPositiveBand);
        if self
            .daily
            .iter()
            .chain(self.weekly.iter())
            .any(|b| b.distance_pct.is_none())
        {
            self.issues.push(WatchIssue::NonPositiveBand);
        }
        self.yield_matches_rule = self
            .dividend_per_share
            .as_deref()
            .filter(|_| {
                self.yield_pct.is_some()
                    && self
                        .dividend_basis
                        .as_ref()
                        .is_none_or(|b| b.as_of.to_string() >= self.observed_on)
            })
            .and_then(|v| Decimal::from_str_exact(v).ok())
            .zip(
                self.price
                    .and_then(|p| Decimal::from_str_exact(&p.to_string()).ok()),
            )
            .and_then(|(d, p)| {
                Some(
                    d.checked_mul(Decimal::ONE_HUNDRED)?
                        >= p.checked_mul(Decimal::new(rules.min_yield_bps.into(), 2))?,
                )
            });
        self.status = if !self.issues.is_empty() {
            WatchStatus::Incomplete
        } else if self.yield_matches_rule == Some(true)
            && self.daily.as_ref().is_some_and(|b| b.matches_rule)
            && self.weekly.as_ref().is_some_and(|b| b.matches_rule)
        {
            WatchStatus::Attention
        } else {
            WatchStatus::Waiting
        };
    }
}
pub fn evaluate(
    rules: &WatchRules,
    symbol: &str,
    data: &SecurityMarketData,
    cutoff: NaiveDate,
    checked_at: String,
) -> Observation {
    let day = data
        .calendar
        .iter()
        .copied()
        .filter(|d| *d <= cutoff)
        .max()
        .unwrap_or(cutoff);
    let bars: BTreeMap<_, _> = data
        .bars
        .iter()
        .filter(|b| b.day <= day)
        .map(|b| (b.day, b))
        .collect();
    let current = bars.get(&day);
    let price = current
        .and_then(|b| b.close)
        .filter(|v| v.is_finite() && *v > 0.0);
    let scale = price
        .zip(current.and_then(|b| b.adjusted_close))
        .filter(|(_, a)| a.is_finite() && *a > 0.0)
        .map(|(p, a)| p / a);
    let mut weeks: BTreeMap<(i32, u32), Vec<Option<f64>>> = BTreeMap::new();
    let mut daily = Vec::new();
    let mut sessions = Vec::new();
    for date in data.calendar.iter().filter(|d| **d <= day) {
        let value = bars
            .get(date)
            .and_then(|b| b.adjusted_close)
            .zip(scale)
            .filter(|(v, s)| v.is_finite() && *v > 0.0 && s.is_finite())
            .map(|(v, s)| v * s);
        daily.push(value);
        sessions.push((*date, value));
        let week = date.iso_week();
        weeks
            .entry((week.year(), week.week()))
            .or_default()
            .push(value);
    }
    let weekly: Vec<_> = weeks
        .values()
        .map(|v| {
            if v.iter().all(Option::is_some) {
                v.last().copied().flatten()
            } else {
                None
            }
        })
        .collect();
    let daily = price.and_then(|p| band(&daily, p));
    let weekly = price.and_then(|p| band(&weekly, p));
    let dividends = data
        .dividends
        .as_ref()
        .filter(|_| data.dividend_basis.as_ref().is_none_or(|b| b.as_of >= day))
        .and_then(|d| trailing_dividends(d, day));
    let yield_decimal = dividends
        .zip(price.and_then(|p| Decimal::from_str_exact(&p.to_string()).ok()))
        .and_then(|(d, p)| d.checked_mul(Decimal::ONE_HUNDRED)?.checked_div(p));
    let yield_pct = yield_decimal.and_then(|v| v.to_f64());
    let mut issues = Vec::new();
    if price.is_none() {
        issues.push(WatchIssue::PriceUnavailable);
    }
    if daily.is_none() {
        issues.push(WatchIssue::DailyHistoryIncomplete);
    }
    if weekly.is_none() {
        issues.push(WatchIssue::WeeklyHistoryIncomplete);
    }
    if yield_pct.is_none() {
        issues.push(WatchIssue::DividendUnavailable);
    }
    let mut observation = Observation {
        rules: *rules,
        yield_matches_rule: None,
        symbol: symbol.into(),
        observed_on: day.to_string(),
        checked_at,
        price,
        dividend_per_share: dividends.map(|v| v.normalize().to_string()),
        yield_pct,
        daily,
        weekly,
        status: WatchStatus::Incomplete,
        issues,
        sources: data.sources.clone(),
        dividend_events: data
            .dividends
            .as_ref()
            .map(|events| {
                events
                    .iter()
                    .filter(|e| e.ex_date > day - chrono::Duration::days(365) && e.ex_date <= day)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default(),
        dividend_basis: data.dividend_basis.clone(),
        trends: Some(trends::calculate(&sessions)),
        price_revision: data.price_revision.clone(),
        trend_window_years: Some(crate::models::watch::trends::WINDOW_YEARS),
        dividend_history: data.dividends.as_ref().map(|events| {
            let start = day.checked_sub_months(chrono::Months::new(36)).unwrap();
            DividendWindow {
                start,
                end: day,
                events: events
                    .iter()
                    .filter(|e| e.ex_date >= start && e.ex_date <= day)
                    .cloned()
                    .collect(),
            }
        }),
    };
    observation.apply_rules(rules);
    observation
}
#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::models::market::series::PriceBar;
    pub fn market_fixture() -> (SecurityMarketData, NaiveDate) {
        let first = NaiveDate::from_ymd_opt(2026, 1, 5).unwrap();
        let calendar: Vec<_> = (0..180)
            .map(|i| first + chrono::Duration::days(i))
            .filter(|d| d.weekday().num_days_from_monday() < 5)
            .collect();
        let day = *calendar.last().unwrap();
        let bars = calendar
            .iter()
            .map(|d| PriceBar {
                day: *d,
                close: Some(100.0),
                adjusted_close: Some(100.0),
            })
            .collect();
        (
            SecurityMarketData {
                price_revision: None,
                bars,
                calendar,
                dividend_basis: None,
                dividends: Some(vec![DividendEvent {
                    report_date: None,
                    ex_date: day - chrono::Duration::days(2),
                    cash_per_ten: "50".into(),
                    bonus_per_ten: "0".into(),
                    transfer_per_ten: "0".into(),
                }]),
                sources: vec!["https://example.test/prices".into()],
            },
            day,
        )
    }
    #[test]
    fn evaluate_computes_bands_yield_and_reference_prices() {
        let (data, day) = market_fixture();
        let mut obs = evaluate(&Default::default(), "600036.SS", &data, day, String::new());
        assert_eq!(obs.status, WatchStatus::Attention);
        obs.dividend_per_share = Some("2.016".into());
        obs.price = Some(40.32);
        obs.rules.min_yield_bps = 800;
        let prices = dividend_prices(Some(&obs));
        assert_eq!(
            prices.iter().map(|p| p.price.as_str()).collect::<Vec<_>>(),
            vec!["50.40", "40.32", "33.60", "28.80", "25.20"]
        );
    }
}
