pub(crate) mod analysis;
use rust_decimal::Decimal;
use std::collections::{BTreeMap, HashMap};
fn unconfirmed() -> String {
    "unconfirmed".into()
}
dto! {
    #[serde(deny_unknown_fields)] pub struct HoldingAmounts { #[serde(default = "unconfirmed")] pub price_status: String, pub market_value: String, pub cost_basis: String, pub quantity: Option<String>, pub cost_price: Option<String>, pub current_price: Option<String> }
    pub struct AccountingHolding { #[serde(default)] pub base_currency: String, #[serde(flatten)] pub amounts: HoldingAmounts, pub fx_rate: Option<String>, pub unrealized_profit: Option<String>, pub settled_profit: Option<String>, pub usable: bool }
    pub struct AccountingMetric { pub value: Option<String>, pub missing: usize }
    pub struct AccountingTotals { pub value: AccountingMetric, pub cost: AccountingMetric, pub unrealized: AccountingMetric, pub realized: AccountingMetric }
    pub struct AccountingSnapshot { pub total_value: Option<String>, pub holdings: BTreeMap<String, AccountingHolding>, pub investments: AccountingTotals, pub cash: AccountingTotals }
    #[derive(PartialEq)] pub struct DividendIncome { pub base_currency: String, pub since: String, pub value: String, pub assets_pct: Option<String>, pub missing: Vec<String> }
    #[derive(PartialEq)] pub struct AllocationSlice { pub label: String, pub value: String, pub pct: String }
    pub struct Allocation { pub base_currency: String, pub by_class: Vec<AllocationSlice>, pub by_industry: Vec<AllocationSlice>, pub missing: usize }
    pub struct ProfileAmounts { pub monthly_income: String, pub monthly_expense: String, pub emergency_fund: String, pub liabilities: String }
}
/// A-share stocks whose entitlement is derived from public ex-dividend history.
pub fn has_public_dividends(holding: &crate::models::portfolio::Holding) -> bool {
    holding.asset_class == "股票" && [".SS", ".SZ"].iter().any(|s| holding.symbol.ends_with(s))
}
const MAX_SLICES: usize = 7;
pub const OTHER_STOCKS: &str = "其他股票";
/// Current base-currency weights; stocks outside `industries` share one bucket.
pub fn allocation(
    holdings: &[crate::models::portfolio::Holding],
    accounting: &AccountingSnapshot,
    base_currency: &str,
    industries: &HashMap<String, String>,
) -> crate::AppResult<Allocation> {
    let parse = |s: &str| {
        Decimal::from_str_exact(s)
            .map_err(|_| crate::AppError::Validation("精确会计金额无效".into()))
    };
    let mut by_class = BTreeMap::<String, Decimal>::new();
    let mut by_industry = BTreeMap::<String, Decimal>::new();
    let mut missing = 0;
    for holding in holdings {
        let Some(exact) = accounting.holdings.get(&holding.id) else {
            continue;
        };
        let market = parse(&exact.amounts.market_value)?;
        let rate = match (&exact.fx_rate, exact.usable) {
            (Some(rate), true) => parse(rate)?,
            _ => {
                if !market.is_zero() || !exact.usable {
                    missing += 1;
                }
                continue;
            }
        };
        let value = market
            .checked_mul(rate)
            .ok_or_else(|| crate::AppError::Validation("资产配置金额溢出".into()))?;
        if value <= Decimal::ZERO {
            continue;
        }
        let class = holding.asset_class.clone();
        let industry = if class == "股票" {
            industries
                .get(&holding.symbol)
                .cloned()
                .unwrap_or_else(|| OTHER_STOCKS.into())
        } else {
            class.clone()
        };
        *by_class.entry(class).or_default() += value;
        *by_industry.entry(industry).or_default() += value;
    }
    Ok(Allocation {
        base_currency: base_currency.into(),
        by_class: slices(by_class),
        by_industry: slices(by_industry),
        missing,
    })
}
fn slices(groups: BTreeMap<String, Decimal>) -> Vec<AllocationSlice> {
    let total: Decimal = groups.values().sum();
    let mut sorted: Vec<_> = groups.into_iter().collect();
    sorted.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    if sorted.len() > MAX_SLICES {
        let rest = sorted.split_off(MAX_SLICES - 1);
        sorted.push(("其余".into(), rest.iter().map(|(_, v)| v).sum()));
    }
    sorted
        .into_iter()
        .map(|(label, value)| AllocationSlice {
            label,
            value: value.round_dp(2).normalize().to_string(),
            pct: (value * Decimal::ONE_HUNDRED / total)
                .round_dp(1)
                .normalize()
                .to_string(),
        })
        .collect()
}
impl crate::models::portfolio::FinancialProfile {
    pub fn field_provided(&self, field: crate::models::portfolio::ProfileField) -> bool {
        use crate::models::portfolio::ProfileField;
        if let Some(fields) = &self.provided_fields {
            return fields.contains(&field);
        }
        match field {
            ProfileField::MonthlyIncome => self.monthly_income > 0.0,
            ProfileField::MonthlyExpense => self.monthly_expense > 0.0,
            ProfileField::EmergencyFund => self.emergency_fund > 0.0,
            ProfileField::Liabilities => self.liabilities > 0.0,
            ProfileField::HorizonYears => self.horizon_years > 0 && self.horizon_years != 5,
            ProfileField::MaxDrawdownPct => {
                self.max_drawdown_pct > 0.0 && self.max_drawdown_pct != 15.0
            }
        }
    }
}
pub(crate) fn normalize_profile(
    profile: &crate::models::portfolio::FinancialProfile,
) -> crate::AppResult<crate::models::portfolio::FinancialProfile> {
    use rust_decimal::prelude::ToPrimitive;
    let mut normalized = profile.clone();
    if let Some(exact) = &profile.exact_amounts {
        let value = |s: &str| -> crate::AppResult<f64> {
            super::decimal::parse(s)?
                .to_f64()
                .ok_or_else(|| crate::AppError::Validation("收支金额超出范围".into()))
        };
        normalized.monthly_income = value(&exact.monthly_income)?;
        normalized.monthly_expense = value(&exact.monthly_expense)?;
        normalized.emergency_fund = value(&exact.emergency_fund)?;
        normalized.liabilities = value(&exact.liabilities)?;
    }
    reject!(
        [
            normalized.monthly_income,
            normalized.monthly_expense,
            normalized.emergency_fund,
            normalized.liabilities,
        ]
        .iter()
        .any(|v| !v.is_finite() || *v < 0.0 || *v > 1e15)
            || !(0..=80).contains(&normalized.horizon_years)
            || !normalized.max_drawdown_pct.is_finite()
            || !(0.0..=100.0).contains(&normalized.max_drawdown_pct),
        "财务金额、投资期限或回撤限制无效"
    );
    Ok(normalized)
}
