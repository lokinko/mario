//! Exact persisted accounting and server-owned portfolio totals; floats are projections only.
use crate::db::Database;
use crate::models::accounting as am;
use crate::models::market::dividends::DividendHistory;
use crate::models::market::quotes::{SecurityPriceQuote, SplitEvent};
use crate::models::portfolio::{Holding, HoldingInput, HoldingTradeSummary, Snapshot, TradeKind};
use crate::storage::{params, Connection};
use crate::{AppError as E, AppResult as R};
use rust_decimal::{prelude::ToPrimitive, Decimal};
use std::collections::{BTreeMap, HashMap};
const LIMIT: i64 = 1_000_000_000_000_000;
fn dec(v: &str) -> R<Decimal> {
    Decimal::from_str_exact(v).map_err(|_| E::Validation("精确会计金额无效".into()))
}
fn text(v: Decimal) -> String {
    v.normalize().to_string()
}
fn prod(a: Decimal, b: Decimal) -> R<Decimal> {
    a.checked_mul(b)
        .ok_or_else(|| E::Validation("会计金额计算溢出".into()))
}
fn add(a: Decimal, b: Decimal, msg: &str) -> R<Decimal> {
    a.checked_add(b).ok_or_else(|| E::Validation(msg.into()))
}
pub(super) fn read(conn: &Connection, id: &str) -> R<Option<am::HoldingAmounts>> {
    conn.query_json_opt(
        "SELECT payload FROM holding_amounts WHERE holding_id=$1",
        [id],
    )
}
pub(super) fn put(conn: &Connection, id: &str, a: &am::HoldingAmounts) -> R<()> {
    conn.execute("INSERT INTO holding_amounts(holding_id,payload) VALUES ($1,$2) ON CONFLICT(holding_id) DO UPDATE SET payload=excluded.payload", params![id, serde_json::to_string(a)?])?;
    Ok(())
}
fn amounts_of(
    status: &str,
    mv: f64,
    cb: f64,
    q: Option<f64>,
    cp: Option<f64>,
    cur: Option<f64>,
) -> am::HoldingAmounts {
    am::HoldingAmounts {
        price_status: status.into(),
        market_value: mv.to_string(),
        cost_basis: cb.to_string(),
        quantity: q.map(|v| v.to_string()),
        cost_price: cp.map(|v| v.to_string()),
        current_price: cur.map(|v| v.to_string()),
    }
}
fn from_holding(h: &Holding) -> am::HoldingAmounts {
    amounts_of(
        "unconfirmed",
        h.market_value,
        h.cost_basis,
        h.quantity,
        h.cost_price,
        h.current_price,
    )
}
pub(super) fn normalize(input: &mut HoldingInput) -> R<()> {
    if let Some(v) = &input.exact_values {
        let to_f = |s: &str, m: &str| dec(s)?.to_f64().ok_or_else(|| E::Validation(m.into()));
        let parse = |s: &str| -> R<f64> {
            let n = dec(s)?;
            reject!(
                n < Decimal::ZERO || n > Decimal::from(LIMIT),
                "金额超出范围"
            );
            n.to_f64()
                .ok_or_else(|| E::Validation("金额超出范围".into()))
        };
        input.market_value = parse(&v.market_value)?;
        input.cost_basis = to_f(&v.cost_basis, "成本无效")?;
        input.quantity = v.quantity.as_deref().map(parse).transpose()?;
        input.current_price = v.current_price.as_deref().map(parse).transpose()?;
        input.cost_price = v
            .cost_price
            .as_deref()
            .map(|s| to_f(s, "成本价无效"))
            .transpose()?;
    }
    Ok(())
}
pub(super) fn record_input(conn: &Connection, id: &str, i: &HoldingInput, managed: bool) -> R<()> {
    if i.asset_class == "现金" {
        return Ok(());
    }
    let mut v = i.exact_values.clone().unwrap_or_else(|| {
        amounts_of(
            "manual",
            i.market_value,
            i.cost_basis,
            i.quantity,
            i.cost_price,
            i.current_price,
        )
    });
    if v.price_status != "provisional" {
        v.price_status = "manual".into();
    }
    if managed {
        let trades: Vec<_> = super::trades::load(conn)?
            .into_iter()
            .filter(|t| t.holding_id == id)
            .collect();
        let s = super::corporate::position(conn, id, &trades)?;
        (v.quantity, v.cost_basis, v.cost_price) =
            (Some(s.quantity), s.cost_basis, Some(s.average_cost));
    } else if let (Some(q), Some(p)) = (&v.quantity, &v.cost_price) {
        v.cost_basis = text(prod(dec(q)?, dec(p)?)?);
    }
    if let (Some(q), Some(p)) = (&v.quantity, &v.current_price) {
        v.market_value = text(prod(dec(q)?, dec(p)?)?);
    }
    put(conn, id, &v)
}
pub(super) fn rebuild(
    conn: &Connection,
    h: &Holding,
    s: &HoldingTradeSummary,
) -> R<am::HoldingAmounts> {
    let old = read(conn, &h.id)?;
    let price_status = old
        .as_ref()
        .map_or_else(|| "provisional".into(), |v| v.price_status.clone());
    let price = old
        .and_then(|v| v.current_price)
        .filter(|val| {
            dec(val)
                .ok()
                .and_then(|v| v.to_f64())
                .zip(h.current_price)
                .is_some_and(|(a, b)| (a - b).abs() <= 4.0 * f64::EPSILON * a.abs().max(1.0))
        })
        .or_else(|| h.current_price.map(|p| p.to_string()))
        .unwrap_or_else(|| "0".into());
    let mv = match super::options::get(conn, &h.id)? {
        Some(c) => c.value(dec(&s.quantity)?, dec(&price)?)?,
        None => prod(dec(&s.quantity)?, dec(&price)?)?,
    };
    reject!(mv > Decimal::from(LIMIT), "持仓市值超过允许范围");
    let values = am::HoldingAmounts {
        price_status,
        market_value: text(mv),
        cost_basis: s.cost_basis.clone(),
        quantity: Some(s.quantity.clone()),
        cost_price: Some(s.average_cost.clone()),
        current_price: Some(price),
    };
    put(conn, &h.id, &values)?;
    Ok(values)
}
pub(super) fn apply_quote(conn: &Connection, id: &str, qty: f64, q: &SecurityPriceQuote) -> R<()> {
    let snap = Database::snapshot_on(conn)?;
    let h = snap
        .holdings
        .iter()
        .find(|h| h.id == id)
        .ok_or_else(|| E::Validation("持仓不存在".into()))?;
    let mut v = read(conn, id)?.unwrap_or_else(|| from_holding(h));
    if let Some(s) = snap.holding_trade_summaries.get(id) {
        (v.quantity, v.cost_basis, v.cost_price) = (
            Some(s.quantity.clone()),
            s.cost_basis.clone(),
            Some(s.average_cost.clone()),
        );
    } else {
        if v.quantity
            .as_deref()
            .map(dec)
            .transpose()?
            .and_then(|x| x.to_f64())
            != Some(qty)
        {
            v.quantity = Some(qty.to_string());
        }
        if let Some(p) = &v.cost_price {
            v.cost_basis = text(prod(dec(v.quantity.as_deref().unwrap())?, dec(p)?)?);
        }
    }
    v.current_price = Some(q.exact_close.clone().unwrap_or_else(|| q.close.to_string()));
    v.price_status = "quoted".into();
    v.market_value = text(prod(
        dec(v.quantity.as_deref().unwrap())?,
        dec(v.current_price.as_deref().unwrap())?,
    )?);
    put(conn, id, &v)
}
pub(super) fn set_market_value(conn: &Connection, h: &Holding, amount: Decimal) -> R<()> {
    if h.asset_class == "现金" {
        return Ok(());
    }
    let mut v = read(conn, &h.id)?.unwrap_or_else(|| from_holding(h));
    (v.market_value, v.price_status) = (text(amount), "manual".into());
    if let Some(q) = v
        .quantity
        .as_deref()
        .map(dec)
        .transpose()?
        .filter(|q| !q.is_zero())
    {
        v.current_price = Some(text(
            amount
                .checked_div(q)
                .ok_or_else(|| E::Validation("单位价格计算失败".into()))?,
        ));
    }
    put(conn, &h.id, &v)
}
pub(super) fn initialize(conn: &Connection) -> R<()> {
    for h in &Database::snapshot_on(conn)?.holdings {
        if h.asset_class != "现金" && read(conn, &h.id)?.is_none() {
            put(conn, &h.id, &from_holding(h))?;
        }
    }
    Ok(())
}
pub(super) fn split_reference(conn: &Connection, id: &str, split: &SplitEvent) -> R<()> {
    if let Some(mut v) = read(conn, id)? {
        v.price_status = "corporate_pending_price".into();
        if let Some(p) = &v.current_price {
            let ratio = super::trades::split_ratio(split)?;
            v.current_price =
                Some(text(dec(p)?.checked_div(ratio).ok_or_else(|| {
                    E::Validation("公司行动参考价格溢出".into())
                })?));
            put(conn, id, &v)?;
        }
    }
    Ok(())
}
pub(super) fn build_with_loaded(
    conn: &Connection,
    snap: &super::snapshot::SnapshotData,
    mut stored_amounts: HashMap<String, am::HoldingAmounts>,
) -> R<am::AccountingSnapshot> {
    let base = &snap.profile.base_currency;
    let need_fx = snap.holdings.iter().any(|h| {
        !h.currency.eq_ignore_ascii_case(base) && h.fx_rate_source.starts_with("central_")
    });
    let fx_book = if need_fx {
        super::fx::book_on(conn, base)?
    } else {
        None
    };
    let mut holdings = BTreeMap::new();
    for h in &snap.holdings {
        let stored = stored_amounts.remove(&h.id);
        let auth = stored.is_some();
        let mut v = stored.unwrap_or_else(|| from_holding(h));
        let summary = snap.holding_trade_summaries.get(&h.id);
        if let Some(s) = summary {
            (v.quantity, v.cost_basis, v.cost_price) = (
                Some(s.quantity.clone()),
                s.cost_basis.clone(),
                Some(s.average_cost.clone()),
            );
        }
        if h.asset_class == "现金" {
            if let Some(c) = snap.cash_balances.iter().find(|b| b.holding_id == h.id) {
                v.market_value = c.amount.clone();
            }
        } else if !auth {
            if let (Some(q), Some(p)) = (&v.quantity, &v.current_price) {
                v.market_value = text(prod(dec(q)?, dec(p)?)?);
            }
        }
        let anchor = snap
            .option_contracts
            .values()
            .any(|c| c.underlying_id == h.id)
            && v.quantity
                .as_deref()
                .map(dec)
                .transpose()?
                .is_some_and(|q| q.is_zero())
            && dec(&v.market_value)?.is_zero()
            && dec(&v.cost_basis)?.is_zero();
        let unrealized =
            if dec(&v.cost_basis)? != Decimal::ZERO || snap.option_contracts.contains_key(&h.id) {
                Some(text(dec(&v.market_value)? - dec(&v.cost_basis)?))
            } else if anchor || summary.is_some_and(|s| s.quantity == "0") {
                Some("0".into())
            } else {
                None
            };
        holdings.insert(
            h.id.clone(),
            am::AccountingHolding {
                base_currency: base.clone(),
                amounts: v,
                fx_rate: super::fx::exact_rate_from_book(fx_book.as_ref(), h, base)?,
                unrealized_profit: unrealized,
                settled_profit: summary
                    .map(|s| s.settled_profit.clone())
                    .or_else(|| anchor.then(|| "0".into())),
                usable: !snap.cleared_trade_holdings.contains(&h.id)
                    && !snap
                        .corporate_actions
                        .iter()
                        .any(|a| a.holding_id == h.id && !a.applied && !a.dismissed),
            },
        );
    }
    let totals = |cash: bool| -> R<am::AccountingTotals> {
        let sel: Vec<_> = snap
            .holdings
            .iter()
            .filter(|h| (h.asset_class == "现金") == cash)
            .map(|h| &holdings[&h.id])
            .collect();
        let metric =
            |pick: fn(&am::AccountingHolding) -> Option<&String>| -> R<am::AccountingMetric> {
                let (mut total, mut known, mut missing) = (Decimal::ZERO, 0, 0);
                for h in &sel {
                    let Some(raw) = pick(h).filter(|_| h.usable) else {
                        missing += 1;
                        continue;
                    };
                    let amt = dec(raw)?;
                    if let Some(r) = &h.fx_rate {
                        total = add(total, prod(amt, dec(r)?)?, "组合合计超出范围")?;
                        known += 1;
                    } else if amt.is_zero() {
                        known += 1;
                    } else {
                        missing += 1;
                    }
                }
                Ok(am::AccountingMetric {
                    value: (sel.is_empty() || known > 0).then(|| text(total)),
                    missing,
                })
            };
        Ok(am::AccountingTotals {
            value: metric(|h| Some(&h.amounts.market_value))?,
            cost: metric(|h| h.unrealized_profit.as_ref().map(|_| &h.amounts.cost_basis))?,
            unrealized: metric(|h| h.unrealized_profit.as_ref())?,
            realized: metric(|h| h.settled_profit.as_ref())?,
        })
    };
    let (investments, cash) = (totals(false)?, totals(true)?);
    let total_value = if investments.value.missing == 0 && cash.value.missing == 0 {
        investments
            .value
            .value
            .as_deref()
            .zip(cash.value.value.as_deref())
            .map(|(a, b)| Ok::<_, E>(text(add(dec(a)?, dec(b)?, "总资产超出范围")?)))
            .transpose()?
    } else {
        None
    };
    Ok(am::AccountingSnapshot {
        total_value,
        holdings,
        investments,
        cash,
    })
}
/// A-share entitlement is the position held before each public ex-date; other holdings fall back to recorded gross dividends.
pub(super) fn trailing_dividends(
    snap: &Snapshot,
    histories: &BTreeMap<String, DividendHistory>,
    today: chrono::NaiveDate,
) -> R<am::DividendIncome> {
    let acc = snap
        .accounting
        .as_ref()
        .ok_or_else(|| E::Validation("缺少精确会计数据".into()))?;
    let (since, mut total, mut missing) = (
        today - chrono::Duration::days(365),
        Decimal::ZERO,
        Vec::new(),
    );
    for h in &snap.holdings {
        let Some(exact) = acc.holdings.get(&h.id) else {
            continue;
        };
        let trades: Vec<_> = snap
            .holding_trades
            .iter()
            .filter(|t| t.holding_id == h.id)
            .cloned()
            .collect();
        let held = exact
            .amounts
            .quantity
            .as_deref()
            .map(dec)
            .transpose()?
            .is_some_and(|q| q > Decimal::ZERO);
        let mut amount = Decimal::ZERO;
        if am::has_public_dividends(h) {
            let Some(hist) = histories.get(&h.symbol) else {
                if held || !trades.is_empty() {
                    missing.push(h.name.clone());
                }
                continue;
            };
            if trades.is_empty() {
                if held {
                    missing.push(h.name.clone());
                }
                continue;
            }
            let splits: Vec<_> = snap
                .corporate_actions
                .iter()
                .filter(|a| a.holding_id == h.id && a.applied)
                .map(|a| a.split.clone())
                .collect();
            for ev in hist
                .events
                .iter()
                .filter(|e| e.ex_date > since && e.ex_date <= today)
            {
                let ex = ev.ex_date.to_string();
                let before: Vec<_> = trades
                    .iter()
                    .filter(|t| t.occurred_on < ex)
                    .cloned()
                    .collect();
                let sp: Vec<_> = splits
                    .iter()
                    .filter(|s| s.effective_on < ex)
                    .cloned()
                    .collect();
                let shares = dec(&super::trades::position_with_splits(&before, &sp)?.quantity)?;
                amount = add(
                    amount,
                    prod(shares, dec(&ev.cash_per_ten)?)? / Decimal::TEN,
                    "分红合计超出范围",
                )?;
            }
        } else {
            let (start, end) = (since.to_string(), today.to_string());
            for t in trades.iter().filter(|t| {
                t.kind == TradeKind::Dividend && t.occurred_on > start && t.occurred_on <= end
            }) {
                amount = add(amount, dec(&t.gross_amount)?, "分红合计超出范围")?;
            }
        }
        if amount.is_zero() {
            continue;
        }
        let Some(rate) = exact.fx_rate.as_deref().filter(|_| exact.usable) else {
            missing.push(h.name.clone());
            continue;
        };
        total = add(total, prod(amount, dec(rate)?)?, "分红合计超出范围")?;
    }
    let value = total.round_dp(2);
    let assets_pct = acc
        .total_value
        .as_deref()
        .map(dec)
        .transpose()?
        .filter(|a| *a > Decimal::ZERO)
        .map(|a| text((value * Decimal::ONE_HUNDRED / a).round_dp(2)));
    Ok(am::DividendIncome {
        base_currency: snap.profile.base_currency.clone(),
        since: since.to_string(),
        value: text(value),
        assets_pct,
        missing,
    })
}
pub(super) fn validate(conn: &Connection) -> R<()> {
    let p = Database::snapshot_on(conn)?.profile;
    let n = am::normalize_profile(&p)?;
    reject!(
        p.monthly_income != n.monthly_income
            || p.monthly_expense != n.monthly_expense
            || p.emergency_fund != n.emergency_fund
            || p.liabilities != n.liabilities,
        "精确财务资料与数值投影不一致"
    );
    let rows = conn.query_all(
        "SELECT a.holding_id,a.payload,h.asset_class,h.market_value,h.cost_basis,h.quantity,h.cost_price,h.current_price FROM holding_amounts a JOIN holdings h ON h.id=a.holding_id",
        [], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, f64>(3)?, r.get::<_, f64>(4)?, r.get::<_, Option<f64>>(5)?, r.get::<_, Option<f64>>(6)?, r.get::<_, Option<f64>>(7)?)),
    )?;
    let same = |src: &str, view: f64, signed: bool| -> R<bool> {
        let s = dec(src)?;
        if (!signed && s < Decimal::ZERO) || s.abs() > Decimal::from(LIMIT) {
            return Ok(false);
        }
        let v = s
            .to_f64()
            .ok_or_else(|| E::Validation("金额超出范围".into()))?;
        Ok((v - view).abs() <= 4.0 * f64::EPSILON * v.abs().max(1.0))
    };
    for (id, payload, class, market, cost, qty, cp, cur) in rows {
        let signed = super::options::get(conn, &id)?
            .is_some_and(|c| c.side == crate::models::options::OptionSide::Short);
        let v: am::HoldingAmounts = serde_json::from_str(&payload)?;
        reject!(
            !matches!(
                v.price_status.as_str(),
                "manual" | "quoted" | "unconfirmed" | "provisional" | "corporate_pending_price"
            ) || class == "现金"
                || !same(&v.market_value, market, signed)?
                || !same(&v.cost_basis, cost, class == "期权")?,
            "精确会计记录与资产投影不一致"
        );
        for (src, view) in [
            (v.quantity, qty),
            (v.cost_price, cp),
            (v.current_price, cur),
        ] {
            reject!(
                match (src.as_deref(), view) {
                    (Some(s), Some(vw)) => !same(s, vw, false)?,
                    (None, None) => false,
                    _ => true,
                },
                "精确数量或价格与资产投影不一致"
            );
        }
    }
    Ok(())
}
