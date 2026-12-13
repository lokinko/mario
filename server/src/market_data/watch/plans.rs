//! Parse disclosed plans without feeding proposals or future dates into implemented TTM history.
use crate::models::market::dividend_plans::{DividendPlan, PlanIssue, PlanStage};
use crate::models::market::{canonical_symbol, is_a_share_stock};
use crate::AppResult;
use chrono::{Days, NaiveDate};
use rust_decimal::Decimal;
use serde_json::Value;
use std::collections::BTreeSet;
fn date(value: &Value, issues: &mut Vec<PlanIssue>) -> Option<NaiveDate> {
    if value.is_null() {
        return None;
    }
    match value
        .as_str()
        .and_then(|s| s.get(..10))
        .and_then(|s| s.parse().ok())
    {
        Some(date) => Some(date),
        None => {
            if !issues.contains(&PlanIssue::InvalidDates) {
                issues.push(PlanIssue::InvalidDates);
            }
            None
        }
    }
}
fn amount(value: &Value, issues: &mut Vec<PlanIssue>) -> Option<String> {
    if value.is_null() {
        return None;
    }
    let raw = value
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| value.to_string());
    match Decimal::from_str_exact(&raw)
        .ok()
        .filter(|v| *v >= Decimal::ZERO)
    {
        Some(value) => Some(value.normalize().to_string()),
        None => {
            if !issues.contains(&PlanIssue::InvalidAmount) {
                issues.push(PlanIssue::InvalidAmount);
            }
            None
        }
    }
}
pub(super) fn parse(
    payload: &Value,
    symbol: &str,
    today: NaiveDate,
    sources: &[String],
) -> AppResult<Vec<DividendPlan>> {
    let normalized = canonical_symbol(symbol)?;
    reject!(!is_a_share_stock(&normalized), "分红计划仅支持沪深 A 股");
    let rows = payload["result"]["data"]
        .as_array()
        .ok_or_else(super::bad)?;
    if payload["success"] != true
        || payload["result"]["pages"] != 1
        || payload["result"]["count"].as_u64() != Some(rows.len() as u64)
    {
        return Err(super::bad());
    }
    let mut plans = Vec::new();
    let mut seen = BTreeSet::new();
    let since = today.checked_sub_days(Days::new(730)).unwrap_or(today);
    for row in rows {
        if row["SECUCODE"] != symbol.replace(".SS", ".SH") || row["SECURITY_CODE"] != symbol[..6] {
            return Err(super::bad());
        }
        let report_date: NaiveDate = row["REPORT_DATE"]
            .as_str()
            .and_then(|s| s.get(..10))
            .ok_or_else(super::bad)?
            .parse()
            .map_err(|_| super::bad())?;
        let mut issues = Vec::new();
        let initial = date(&row["PLAN_NOTICE_DATE"], &mut issues);
        let announced_on = date(&row["NOTICE_DATE"], &mut issues)
            .or(initial)
            .ok_or_else(super::bad)?;
        if announced_on > today {
            continue;
        }
        let progress = row["ASSIGN_PROGRESS"].as_str().unwrap_or_default();
        let stage = match progress {
            "预披露" => PlanStage::Preannounced,
            "董事会决议通过" | "董事会预案" | "预案" => PlanStage::Proposed,
            "股东大会决议通过" | "股东大会通过" => PlanStage::Approved,
            "实施分配" => PlanStage::Scheduled,
            "取消分配" | "方案取消" | "股东大会否决" => PlanStage::Cancelled,
            "不分配" | "不分红" => PlanStage::NoDistribution,
            _ => {
                issues.push(PlanIssue::UnknownProgress);
                PlanStage::Unknown
            }
        };
        let mut record_date = date(&row["EQUITY_RECORD_DATE"], &mut issues);
        let mut ex_date = date(&row["EX_DIVIDEND_DATE"], &mut issues);
        if record_date
            .zip(ex_date)
            .is_some_and(|(record, ex)| record > ex)
        {
            record_date = None;
            ex_date = None;
            if !issues.contains(&PlanIssue::InvalidDates) {
                issues.push(PlanIssue::InvalidDates);
            }
        }
        if announced_on < since
            && [record_date, ex_date]
                .iter()
                .flatten()
                .all(|date| *date < today)
        {
            continue;
        }
        let id = format!("{symbol}:{report_date}:{}", initial.unwrap_or(announced_on));
        if !seen.insert(id.clone()) {
            return Err(super::bad());
        }
        plans.push(DividendPlan {
            id,
            symbol: symbol.into(),
            report_date,
            announced_on,
            stage,
            source_progress: progress.into(),
            profile: row["IMPL_PLAN_PROFILE"]
                .as_str()
                .unwrap_or_default()
                .chars()
                .take(2000)
                .collect(),
            cash_per_ten: amount(&row["PRETAX_BONUS_RMB"], &mut issues),
            bonus_per_ten: amount(&row["BONUS_RATIO"], &mut issues),
            transfer_per_ten: amount(&row["IT_RATIO"], &mut issues),
            record_date,
            ex_date,
            payment_date: None,
            issues,
            sources: std::iter::once(format!(
                "https://data.eastmoney.com/yjfp/detail/{}.html",
                &symbol[..6]
            ))
            .chain(sources.iter().cloned())
            .collect(),
        });
    }
    Ok(plans)
}
