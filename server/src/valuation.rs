use crate::models::portfolio::{CashBalanceState, CorporateActionRecord, DataIssue, Holding};
use crate::models::portfolio::{IssueCode, PortfolioAllocationChange, PortfolioValuationStatus};
use std::collections::BTreeMap;
pub fn normalize_holding(holding: &Holding, base_currency: &str) -> Option<Holding> {
    let rate = if holding.currency.eq_ignore_ascii_case(base_currency) {
        1.0
    } else {
        holding
            .fx_rate_to_base
            .filter(|rate| rate.is_finite() && *rate > 0.0)?
    };
    let mut normalized = holding.clone();
    normalized.market_value *= rate;
    normalized.cost_basis *= rate;
    normalized.cost_price = normalized.cost_price.map(|value| value * rate);
    normalized.current_price = normalized.current_price.map(|value| value * rate);
    normalized.currency = base_currency.to_ascii_uppercase();
    normalized.fx_rate_to_base = Some(1.0);
    Some(normalized)
}
pub fn issues(
    base_currency: &str,
    holdings: &[Holding],
    corporate_actions: &[CorporateActionRecord],
    quarantined_ids: &[String],
    cash_balances: &[CashBalanceState],
) -> PortfolioValuationStatus {
    let base_currency = base_currency.trim().to_ascii_uppercase();
    let mut issues = Vec::new();
    let mut missing_fx_holdings = Vec::new();
    for holding in holdings {
        let mut add = |code, message: String| {
            issues.push(DataIssue {
                code,
                holding_ids: vec![holding.id.clone()],
                currency: Some(holding.currency.clone()),
                message,
            })
        };
        if !holding.currency.eq_ignore_ascii_case(&base_currency)
            && holding
                .fx_rate_to_base
                .is_none_or(|rate| !rate.is_finite() || rate <= 0.0)
        {
            missing_fx_holdings.push(holding.name.clone());
            add(
                IssueCode::MissingFxRate,
                format!("{} 缺少 {} 汇率", holding.name, holding.currency),
            );
        }
        if quarantined_ids.contains(&holding.id) {
            add(
                IssueCode::QuarantinedTrades,
                format!("{} 的交易链待修复", holding.name),
            );
        }
        if corporate_actions
            .iter()
            .any(|a| a.holding_id == holding.id && !a.applied && !a.dismissed)
        {
            add(
                IssueCode::PendingCorporateAction,
                format!("{} 有待确认的拆合股", holding.name),
            );
        }
        if cash_balances
            .iter()
            .any(|b| b.holding_id == holding.id && b.needs_reconciliation)
        {
            add(
                IssueCode::CashNeedsReconciliation,
                format!("{} 待核对", holding.name),
            );
        }
    }
    let undated_holding_count = holdings
        .iter()
        .filter(|h| h.valuation_date.trim().is_empty())
        .count();
    let mut valuation_dates = holdings
        .iter()
        .map(|h| h.valuation_date.trim().to_owned())
        .filter(|d| !d.is_empty())
        .collect::<Vec<_>>();
    valuation_dates.sort();
    valuation_dates.dedup();
    PortfolioValuationStatus {
        comparable: !issues.iter().any(|i| i.code.blocks_portfolio_value()),
        base_currency,
        missing_fx_holdings,
        undated_holding_count,
        aligned_valuation_date: (undated_holding_count == 0 && valuation_dates.len() == 1)
            .then(|| valuation_dates[0].clone()),
        valuation_dates,
        issues,
    }
}
pub fn allocation_changes(
    previous_holdings: &[Holding],
    current_holdings: &[Holding],
    base_currency: &str,
) -> Vec<PortfolioAllocationChange> {
    let aggregate = |holdings: &[Holding]| {
        let mut values = BTreeMap::<String, f64>::new();
        for holding in holdings {
            if let Some(normalized) = normalize_holding(holding, base_currency) {
                *values.entry(holding.asset_class.clone()).or_default() += normalized.market_value;
            }
        }
        values
    };
    let previous = aggregate(previous_holdings);
    let current = aggregate(current_holdings);
    let previous_total = previous.values().sum::<f64>();
    let current_total = current.values().sum::<f64>();
    let mut categories = BTreeMap::<String, ()>::new();
    for category in previous.keys().chain(current.keys()) {
        categories.insert(category.clone(), ());
    }
    let mut changes = categories
        .into_keys()
        .map(|asset_class| {
            let previous_value = previous.get(&asset_class).copied().unwrap_or_default();
            let current_value = current.get(&asset_class).copied().unwrap_or_default();
            let previous_pct = if previous_total > 0.0 {
                previous_value / previous_total * 100.0
            } else {
                0.0
            };
            let current_pct = if current_total > 0.0 {
                current_value / current_total * 100.0
            } else {
                0.0
            };
            PortfolioAllocationChange {
                asset_class,
                previous_value,
                current_value,
                value_change: current_value - previous_value,
                previous_pct,
                current_pct,
                pct_point_change: current_pct - previous_pct,
            }
        })
        .collect::<Vec<_>>();
    changes.sort_by(|left, right| {
        right
            .value_change
            .abs()
            .total_cmp(&left.value_change.abs())
            .then_with(|| left.asset_class.cmp(&right.asset_class))
    });
    changes
}
