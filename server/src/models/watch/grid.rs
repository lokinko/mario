use crate::{AppError, AppResult};
use rust_decimal::{prelude::ToPrimitive, Decimal};
use std::collections::BTreeSet;
const LOT: u64 = 100;
ce! {
    pub enum SizeUnit { Amount, BudgetPct }
    pub enum GridSide { Buy, Sell }
}
dto! {
    #[derive(PartialEq)] #[serde(deny_unknown_fields)] pub struct GridLevel { pub price: String, pub size: String }
    #[derive(PartialEq)] #[serde(deny_unknown_fields)] pub struct GridPlan { pub budget: String, pub base_price: String, pub size_unit: SizeUnit, pub levels: Vec<GridLevel> }
}
sdto! {
    pub struct GridProjection { pub top_price: Option<String>, pub levels: Vec<GridPrice>, pub scenarios: Vec<GridScenario> }
    pub struct GridPrice { pub price: String, pub side: GridSide, pub target_amount: String, pub shares: u64, pub amount: String, pub cumulative_amount: Option<String>, pub budget_pct: Option<String> }
    pub struct GridScenario { pub deepest_price: String, pub invested_amount: String, pub budget_pct: String, pub bought_shares: u64, pub average_cost: String, pub base_profit: String, pub base_return_pct: String, pub sold_shares: u64, pub remaining_shares: u64, pub sale_proceeds: String, pub top_profit: Option<String>, pub top_return_pct: Option<String> }
}
fn decimal(value: &str, max: u64) -> Option<Decimal> {
    Decimal::from_str_exact(value)
        .ok()
        .filter(|v| *v >= Decimal::ZERO && *v <= Decimal::from(max) && v.scale() <= 2)
}
fn price(value: &str) -> Option<Decimal> {
    decimal(value, 1_000_000).filter(|v| *v > Decimal::ZERO)
}
impl GridPlan {
    pub fn validate(&self) -> AppResult<()> {
        let invalid = |message: &str| AppError::Validation(message.into());
        reject!(
            decimal(&self.budget, 1_000_000_000_000).is_none_or(|b| b.is_zero()),
            "请填写大于 0、最多两位小数且不超过一万亿元的配置金额",
        );
        let base = price(&self.base_price)
            .ok_or_else(|| invalid("基准价须为大于 0、最多两位小数且不超过 100 万元的价格"))?;
        reject!(
            self.levels.is_empty() || self.levels.len() > 100,
            "请设置 1 至 100 个网格档位"
        );
        let max_size = match self.size_unit {
            SizeUnit::Amount => 1_000_000_000_000,
            SizeUnit::BudgetPct => 1_000,
        };
        let mut prices = BTreeSet::new();
        let mut buys = false;
        for level in &self.levels {
            let p = price(&level.price)
                .filter(|p| *p != base && prices.insert(*p))
                .ok_or_else(|| {
                    invalid("档位价格须为大于 0、最多两位小数、互不重复且不等于基准价的价格")
                })?;
            let size = decimal(&level.size, max_size).ok_or_else(|| {
                invalid("每档规模须为最多两位小数的非负数，金额不超过一万亿元、比例不超过 1000%")
            })?;
            buys |= p < base && size > Decimal::ZERO;
        }
        reject!(!buys, "至少在基准价以下设置一档买入规模");
        Ok(())
    }
    /// Callers validate first; the projection never trims sizes to fit the budget.
    pub fn project(&self) -> GridProjection {
        let budget = Decimal::from_str_exact(&self.budget).unwrap_or_default();
        let base = Decimal::from_str_exact(&self.base_price).unwrap_or_default();
        let mut levels: Vec<_> = self
            .levels
            .iter()
            .map(|level| {
                let price = Decimal::from_str_exact(&level.price).unwrap_or_default();
                let size = Decimal::from_str_exact(&level.size).unwrap_or_default();
                let target = match self.size_unit {
                    SizeUnit::Amount => size,
                    SizeUnit::BudgetPct => budget * size / Decimal::ONE_HUNDRED,
                };
                let lots = (target / price / Decimal::from(LOT)).floor();
                (price, target, lots.to_u64().unwrap_or(0) * LOT)
            })
            .collect();
        levels.sort_unstable_by(|a, b| b.0.cmp(&a.0));
        let buys: Vec<_> = levels.iter().filter(|l| l.0 < base).collect();
        let mut sells: Vec<_> = levels.iter().filter(|l| l.0 > base).collect();
        sells.reverse();
        let top = sells.last().map(|l| l.0);
        let mut invested = Decimal::ZERO;
        let mut bought = 0_u64;
        let mut cumulative = Vec::new();
        let mut scenarios = Vec::new();
        for &&(price, _, shares) in &buys {
            invested += price * Decimal::from(shares);
            bought += shares;
            cumulative.push((price, invested));
            if bought == 0 {
                continue;
            }
            let held = Decimal::from(bought);
            let base_profit = base * held - invested;
            let mut remaining = bought;
            let mut proceeds = Decimal::ZERO;
            for &&(sell_price, _, requested) in &sells {
                let units = requested.min(remaining);
                proceeds += sell_price * Decimal::from(units);
                remaining -= units;
            }
            let top_profit = top.map(|t| proceeds + t * Decimal::from(remaining) - invested);
            scenarios.push(GridScenario {
                deepest_price: money(price),
                invested_amount: money(invested),
                budget_pct: percent(invested / budget),
                bought_shares: bought,
                average_cost: format!("{:.4}", (invested / held).round_dp(4)),
                base_profit: money(base_profit),
                base_return_pct: percent(base_profit / invested),
                sold_shares: bought - remaining,
                remaining_shares: remaining,
                sale_proceeds: money(proceeds),
                top_profit: top_profit.map(money),
                top_return_pct: top_profit.map(|p| percent(p / invested)),
            });
        }
        GridProjection {
            top_price: top.map(money),
            levels: levels
                .iter()
                .map(|&(price, target, shares)| {
                    let reached = cumulative.iter().find(|c| c.0 == price).map(|c| c.1);
                    GridPrice {
                        price: money(price),
                        side: if price < base {
                            GridSide::Buy
                        } else {
                            GridSide::Sell
                        },
                        target_amount: money(target),
                        shares,
                        amount: money(price * Decimal::from(shares)),
                        cumulative_amount: reached.map(money),
                        budget_pct: reached.map(|c| percent(c / budget)),
                    }
                })
                .collect(),
            scenarios,
        }
    }
}
fn money(value: Decimal) -> String {
    format!("{:.2}", value.round_dp(2))
}
fn percent(value: Decimal) -> String {
    format!("{:.4}", (value * Decimal::ONE_HUNDRED).round_dp(4))
}
