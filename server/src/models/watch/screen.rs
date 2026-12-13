//! Account-specific projections. Never persist these in shared market or personal history.
use super::{rules::BandMode, BandReference, Observation, WatchStatus};
use crate::models::market::{
    annuals::{AnnualReport, WatchFacts},
    dividends::{DividendEvent, DividendHistory},
};
use chrono::{Datelike, NaiveDate};
use rust_decimal::{prelude::ToPrimitive, Decimal};

se! { pub enum Condition { Yield, Daily, Weekly } }
sdto! {
    pub struct Gap {
        pub condition: Condition,
        pub boundary: Option<f64>,
        pub change_pct: Option<f64>,
    }
    pub struct PreviousClose {
        pub day: String,
        pub checks: [bool;3],
    }
    pub struct DividendYear {
        pub year: i32,
        pub paid: Option<bool>,
        pub events: Vec<DividendEvent>,
    }
    pub struct Evidence {
        pub dividends: Vec<DividendYear>,
        pub dividend_sources: Vec<String>,
        pub dividend_fetched_at: Option<String>,
        pub reports: Vec<AnnualReport>,
        pub annual_source: Option<String>,
        pub fetched_at: Option<String>,
    }
    pub struct Screen {
        pub reference_day: Option<NaiveDate>,
        pub gap: Option<Gap>,
        pub continuous_dividends: Option<bool>,
        pub profitable: Option<bool>,
        pub roe_passed: Option<bool>,
        pub average_roe: Option<String>,
        pub last_report_year: Option<i32>,
        pub dividend_as_of: Option<NaiveDate>,
        pub annual_refresh_failed: bool,
        #[serde(skip_serializing_if="Option::is_none")]
        pub evidence: Option<Evidence>,
    }
}

impl Observation {
    pub fn valid_checks(&self) -> Option<[bool; 3]> {
        if self.status == WatchStatus::Incomplete || !self.issues.is_empty() {
            return None;
        }
        let daily = self.daily.as_ref()?;
        let weekly = self.weekly.as_ref()?;
        daily.distance_pct?;
        weekly.distance_pct?;
        Some([
            self.yield_matches_rule?,
            daily.matches_rule,
            weekly.matches_rule,
        ])
    }
    pub fn previous_close(&self) -> Option<PreviousClose> {
        Some(PreviousClose {
            day: self.observed_on.clone(),
            checks: self.valid_checks()?,
        })
    }
    fn gap(&self) -> Option<Gap> {
        let checks = self.valid_checks()?;
        let price = self.price.filter(|v| v.is_finite() && *v > 0.0)?;
        let (condition, boundary) = match checks {
            [false, true, true] => {
                let target = Decimal::from_str_exact(self.dividend_per_share.as_ref()?)
                    .ok()?
                    .checked_mul(Decimal::from(10000))?
                    .checked_div(Decimal::from(self.rules.min_yield_bps))?
                    .to_f64()?;
                (Condition::Yield, target)
            }
            [true, false, true] | [true, true, false] => {
                let (kind, band, rule) = if !checks[1] {
                    (Condition::Daily, self.daily.as_ref()?, self.rules.daily)
                } else {
                    (Condition::Weekly, self.weekly.as_ref()?, self.rules.weekly)
                };
                let reference = match rule.reference {
                    BandReference::Lower => band.lower,
                    BandReference::Middle => band.middle,
                    BandReference::Upper => band.upper,
                };
                let offset = f64::from(rule.offset_bps) / 10000.0;
                let target = if rule.mode == BandMode::Near && price < reference {
                    reference * (1.0 - offset)
                } else {
                    reference * (1.0 + offset)
                };
                (kind, target)
            }
            _ => return None,
        };
        // Zero cash dividends cannot meet a positive yield threshold at any positive price.
        let boundary = (boundary > 0.0 && boundary.is_finite()).then_some(boundary);
        let change_pct = boundary
            .map(|b| (b / price - 1.0) * 100.0)
            .filter(|v| v.is_finite());
        Some(Gap {
            condition,
            boundary,
            change_pct,
        })
    }
}

fn dividend_years(history: Option<&DividendHistory>, today: NaiveDate) -> Vec<DividendYear> {
    let earliest = history.and_then(|h| h.events.iter().map(|e| e.ex_date).min());
    (today.year() - 5..today.year())
        .rev()
        .map(|year| {
            let events: Vec<_> = history
                .into_iter()
                .flat_map(|h| &h.events)
                .filter(|e| {
                    e.ex_date.year() == year
                        && Decimal::from_str_exact(&e.cash_per_ten).is_ok_and(|d| d > Decimal::ZERO)
                })
                .cloned()
                .collect();
            // The provider gives an end date only. Never infer a zero before known coverage.
            let paid = if !events.is_empty() {
                Some(true)
            } else if earliest.is_some_and(|d| d.year() < year)
                && history.is_some_and(|h| {
                    h.basis.as_of >= NaiveDate::from_ymd_opt(year, 12, 31).unwrap()
                })
            {
                Some(false)
            } else {
                None
            };
            DividendYear { year, paid, events }
        })
        .collect()
}
fn all_known(values: impl Iterator<Item = Option<bool>>) -> Option<bool> {
    // A missing value cannot hide a confirmed failure in another year.
    let mut result = Some(true);
    for value in values {
        match value {
            Some(false) => return Some(false),
            None => result = None,
            Some(true) => {}
        }
    }
    result
}
pub fn project(
    symbol: &str,
    latest: Option<&Observation>,
    facts: &WatchFacts,
    today: NaiveDate,
    detail: bool,
) -> Screen {
    let history = facts.dividends.get(symbol);
    let dividends = dividend_years(history, today);
    let continuous_dividends = all_known(dividends.iter().map(|y| y.paid));
    let snapshot = facts.annuals.get(symbol);
    let annual = snapshot.and_then(|s| s.history.as_ref());
    let published = |r: &&AnnualReport| r.disclosed_on <= today && r.period.year() < today.year();
    let last_report_year = annual.and_then(|h| {
        h.reports
            .iter()
            .filter(published)
            .map(|r| r.period.year())
            .max()
    });
    let reports = annual
        .map(|h| {
            h.reports
                .iter()
                .filter(published)
                .take(3)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let consecutive = last_report_year.is_some_and(|year| {
        year >= today.year() - if today.month() <= 4 { 2 } else { 1 }
            && reports.len() == 3
            && reports
                .iter()
                .enumerate()
                .all(|(i, r)| r.period.year() == year - i as i32)
    });
    let mut profitable = None;
    let mut roe_passed = None;
    let mut average_roe = None;
    if consecutive {
        profitable = all_known(reports.iter().map(|r| {
            r.adjusted_profit
                .as_deref()
                .and_then(|s| Decimal::from_str_exact(s).ok())
                .map(|p| p > Decimal::ZERO)
        }));
        let sum = reports.iter().try_fold(Decimal::ZERO, |acc, r| {
            acc.checked_add(Decimal::from_str_exact(r.weighted_roe.as_deref()?).ok()?)
        });
        if let Some(sum) = sum {
            roe_passed = Some(sum >= Decimal::from(30));
            average_roe = Some((sum / Decimal::from(3)).normalize().to_string());
        }
    }
    Screen {
        reference_day: facts.reference_day,
        gap: latest.and_then(Observation::gap),
        continuous_dividends,
        profitable,
        roe_passed,
        average_roe,
        last_report_year,
        dividend_as_of: history.map(|h| h.basis.as_of),
        annual_refresh_failed: snapshot.is_some_and(|s| s.failed),
        evidence: detail.then(|| Evidence {
            dividends,
            dividend_fetched_at: history.map(|h| h.basis.fetched_at.clone()),
            dividend_sources: history.map(|h| h.sources.clone()).unwrap_or_default(),
            reports: reports.into_iter().cloned().collect(),
            annual_source: annual.map(|h| h.source.clone()),
            fetched_at: annual.map(|h| h.fetched_at.clone()),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::market::{
        annuals::{AnnualHistory, AnnualSnapshot},
        dividends::DividendBasis,
    };
    use crate::models::watch::{evaluate, rules::BandRule, tests::market_fixture, WatchIssue};
    const SYMBOL: &str = "600900.SS";
    fn date(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }
    fn observation() -> Observation {
        let (data, day) = market_fixture();
        evaluate(&Default::default(), SYMBOL, &data, day, String::new())
    }
    #[test]
    fn gap_requires_two_matches_and_uses_the_nearest_signed_rule_boundary() {
        let mut o = observation();
        assert!(o.gap().is_none());
        let mut rules = o.rules;
        for (mode, bps, reference_price, target) in [
            (BandMode::Near, 200, 90.0, 91.8),
            (BandMode::Near, 200, 110.0, 107.8),
            (BandMode::AtOrAbove, 300, 100.0, 103.0),
            (BandMode::AtOrBelow, -300, 100.0, 97.0),
            (BandMode::AtOrAbove, -500, 120.0, 114.0),
            (BandMode::AtOrBelow, 500, 80.0, 84.0),
        ] {
            rules.daily = BandRule {
                reference: BandReference::Upper,
                mode,
                offset_bps: bps,
            };
            o.daily.as_mut().unwrap().upper = reference_price;
            o.apply_rules(&rules);
            let g = o.gap().unwrap();
            assert_eq!(g.condition, Condition::Daily);
            assert!((g.boundary.unwrap() - target).abs() < 1e-8);
            assert!((g.change_pct.unwrap() - (target - 100.0)).abs() < 1e-8);
        }
        rules.daily = crate::models::watch::rules::WatchRules::default().daily;
        rules.weekly.offset_bps = -100;
        o.apply_rules(&rules);
        let g = o.gap().unwrap();
        assert_eq!(g.condition, Condition::Weekly);
        assert_eq!(g.boundary, Some(99.0));
        rules.min_yield_bps = 600;
        o.apply_rules(&rules);
        assert!(o.gap().is_none());
        rules.weekly.offset_bps = 0;
        o.apply_rules(&rules);
        let g = o.gap().unwrap();
        assert_eq!(g.condition, Condition::Yield);
        assert!((g.boundary.unwrap() - 500.0 / 6.0).abs() < 1e-10);
        o.dividend_per_share = Some("0".into());
        o.apply_rules(&rules);
        assert_eq!(o.gap().unwrap().change_pct, None);
        o.issues.push(WatchIssue::DividendUnavailable);
        assert!(o.gap().is_none() && o.previous_close().is_none());
    }

    fn report(year: i32, profit: Option<&str>, roe: Option<&str>) -> AnnualReport {
        AnnualReport {
            period: date(&format!("{year}-12-31")),
            disclosed_on: date(&format!("{}-04-01", year + 1)),
            adjusted_profit: profit.map(Into::into),
            weighted_roe: roe.map(Into::into),
        }
    }
    fn annual(reports: Vec<AnnualReport>, today: &str) -> Screen {
        let mut facts = WatchFacts::default();
        facts.annuals.insert(
            SYMBOL.into(),
            AnnualSnapshot {
                history: Some(AnnualHistory {
                    reports,
                    source: "https://example.org/annual".into(),
                    fetched_at: "2026-04-01T00:00:00Z".into(),
                }),
                failed: false,
            },
        );
        project(SYMBOL, None, &facts, date(today), true)
    }
    #[test]
    fn checks_adjusted_profit_and_mean_roe_independently_with_exact_thresholds() {
        let mut reports = vec![
            report(2025, Some("1"), Some("9.99")),
            report(2024, Some("0.01"), Some("12.01")),
            report(2023, Some("3"), Some("8")),
            report(2022, Some("0"), None),
        ];
        let screen = annual(reports.clone(), "2026-06-01");
        assert_eq!(
            (screen.profitable, screen.roe_passed),
            (Some(true), Some(true))
        );
        assert_eq!(screen.average_roe.as_deref(), Some("10"));
        assert_eq!(screen.evidence.unwrap().reports.len(), 3);
        reports[0].weighted_roe = Some("9.989999".into());
        reports[1].adjusted_profit = None;
        let screen = annual(reports.clone(), "2026-06-01");
        assert_eq!((screen.profitable, screen.roe_passed), (None, Some(false)));
        reports[0].weighted_roe = None;
        reports[1].adjusted_profit = Some("0".into());
        let screen = annual(reports, "2026-06-01");
        assert_eq!((screen.profitable, screen.roe_passed), (Some(false), None));
    }
    #[test]
    fn unpublished_skipped_and_stale_years_cannot_silently_extend_the_window() {
        let mut reports: Vec<_> = (2022..=2025)
            .rev()
            .map(|y| report(y, Some("1"), Some("10")))
            .collect();
        let before = annual(reports.clone(), "2026-03-31");
        assert_eq!(
            (before.last_report_year, before.profitable),
            (Some(2024), Some(true))
        );
        assert_eq!(before.evidence.unwrap().reports[0].period.year(), 2024);
        let mut stale = reports.clone();
        stale.remove(0);
        assert_eq!(annual(stale, "2026-05-01").profitable, None);
        reports.remove(1);
        let gap = annual(reports, "2026-06-01");
        assert!(gap.roe_passed.is_none() && gap.profitable.is_none());
    }
    #[test]
    fn dividends_require_five_completed_ex_date_years_with_known_coverage() {
        let today = date("2026-12-13");
        let mut facts = WatchFacts::default();
        let a = project(SYMBOL, None, &facts, today, false);
        assert!(a.continuous_dividends.is_none() && a.evidence.is_none());
        let event = |year: i32, cash: &str| DividendEvent {
            report_date: Some(date(&format!("{}-12-31", year - 1))),
            ex_date: date(&format!("{year}-06-01")),
            cash_per_ten: cash.into(),
            bonus_per_ten: "1".into(),
            transfer_per_ten: "0".into(),
        };
        let mut h = DividendHistory {
            basis: DividendBasis {
                as_of: today,
                fetched_at: "2026-12-13T00:00:00Z".into(),
            },
            events: (2022..=2026).map(|y| event(y, "2.01")).collect(),
            sources: vec!["https://example.org/div".into()],
        };
        let mut screen = |h: &DividendHistory| {
            facts.dividends.insert(SYMBOL.into(), h.clone());
            project(SYMBOL, None, &facts, today, true)
        };
        assert_eq!(screen(&h).continuous_dividends, None);
        h.events.push(event(2021, "0"));
        h.events.push(event(2020, "1"));
        assert_eq!(screen(&h).continuous_dividends, Some(false));
        h.events[5].cash_per_ten = "0.01".into();
        let s = screen(&h);
        assert_eq!(s.continuous_dividends, Some(true));
        let years = s.evidence.unwrap().dividends;
        assert_eq!(years.len(), 5);
        assert_eq!((years[0].year, years[4].year), (2025, 2021));
        assert_eq!(years[4].events[0].cash_per_ten, "0.01");
        h.events.retain(|e| e.ex_date.year() < 2025);
        h.basis.as_of = date("2025-12-30");
        assert_eq!(screen(&h).continuous_dividends, None);
        h.basis.as_of = date("2025-12-31");
        assert_eq!(screen(&h).continuous_dividends, Some(false));
    }
}
