//! Disclosed dividend plans are separate from implemented TTM events and account assets.
use super::WatchInput;
use crate::models::market::dividend_plans::{DividendPlan, PlanSnapshot, PlanStage};
use crate::{AppError, AppResult};
use chrono::{Days, NaiveDate};
use std::collections::BTreeMap;
se! { #[derive(Default)] pub enum CalendarScope { #[default] All, Favorites, Public } }
sdto! {
    pub struct CalendarCompany { pub symbol: String, pub name: String, pub personal: bool }
    pub struct CalendarEntry { #[serde(flatten)] pub company: CalendarCompany, pub plan: DividendPlan, pub fetched_at: Option<String> }
    pub struct CalendarCoverage { #[serde(flatten)] pub company: CalendarCompany, pub attempted_at: Option<String>, pub fetched_at: Option<String>, pub refresh_failed: bool }
    pub struct CalendarBoard { pub start: NaiveDate, pub end: NaiveDate, pub as_of: NaiveDate, pub scope: CalendarScope, pub entries: Vec<CalendarEntry>, pub coverage: Vec<CalendarCoverage> }
}
pub fn companies(
    catalog: &super::catalog::Catalog,
    personal: &[WatchInput],
    scope: CalendarScope,
) -> Vec<CalendarCompany> {
    let mut result = BTreeMap::new();
    if scope != CalendarScope::Favorites {
        for company in catalog.industries.iter().flat_map(|i| &i.companies) {
            result.insert(
                company.symbol.clone(),
                CalendarCompany {
                    symbol: company.symbol.clone(),
                    name: company.name.clone(),
                    personal: false,
                },
            );
        }
    }
    for entry in personal {
        if let Some(company) = result.get_mut(&entry.symbol) {
            company.personal = true;
        } else if scope != CalendarScope::Public {
            result.insert(
                entry.symbol.clone(),
                CalendarCompany {
                    symbol: entry.symbol.clone(),
                    name: entry.name.clone(),
                    personal: true,
                },
            );
        }
    }
    result.into_values().collect()
}
impl CalendarBoard {
    pub fn build(
        start: NaiveDate,
        today: NaiveDate,
        scope: CalendarScope,
        snapshots: Vec<(CalendarCompany, PlanSnapshot)>,
    ) -> AppResult<Self> {
        let end = start
            .checked_add_days(Days::new(29))
            .ok_or_else(|| AppError::Validation("日历日期超出范围".into()))?;
        let mut result = Self {
            start,
            end,
            as_of: today,
            scope,
            entries: vec![],
            coverage: vec![],
        };
        for (company, snapshot) in snapshots {
            result.coverage.push(CalendarCoverage {
                company: company.clone(),
                attempted_at: snapshot.attempted_at,
                fetched_at: snapshot.fetched_at.clone(),
                refresh_failed: snapshot.refresh_failed,
            });
            for plan in snapshot.plans {
                if plan.announced_on > today
                    || matches!(plan.stage, PlanStage::Cancelled | PlanStage::NoDistribution)
                {
                    continue;
                }
                let in_range = [plan.record_date, plan.ex_date, plan.payment_date]
                    .iter()
                    .flatten()
                    .any(|d| *d >= start && *d <= end);
                if plan.stage == PlanStage::Scheduled && in_range {
                    result.entries.push(CalendarEntry {
                        company: company.clone(),
                        plan,
                        fetched_at: snapshot.fetched_at.clone(),
                    });
                }
            }
        }
        result.entries.sort_by_key(|row| {
            (
                [
                    row.plan.record_date,
                    row.plan.ex_date,
                    row.plan.payment_date,
                ]
                .into_iter()
                .flatten()
                .filter(|d| *d >= start && *d <= end)
                .min(),
                row.company.symbol.clone(),
                row.plan.id.clone(),
            )
        });
        Ok(result)
    }
}
