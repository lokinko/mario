//! Option associations and quotes share the existing financial transaction boundary.
use crate::models::options as om;
use crate::models::portfolio::Snapshot;
use crate::storage::{params, Connection};
use crate::{db::Database, AppError, AppResult};
use chrono::Utc;
use rust_decimal::{prelude::ToPrimitive, Decimal};
use std::collections::BTreeMap;
use uuid::Uuid;
pub(super) fn get(conn: &Connection, id: &str) -> AppResult<Option<om::OptionContract>> {
    conn.query_json_opt(
        "SELECT payload FROM holding_options WHERE holding_id=$1",
        [id],
    )
}
pub(super) fn guard_parent(s: &Snapshot, c: &om::OptionContract, currency: &str) -> AppResult<()> {
    c.validate()?;
    let p = s
        .holdings
        .iter()
        .find(|h| h.id == c.underlying_id)
        .ok_or_else(|| AppError::Validation("请选择当前账号的标的股票持仓".into()))?;
    reject!(
        p.asset_class != "股票"
            || p.currency != currency
            || s.option_contracts.contains_key(&p.id)
            || s.cleared_trade_holdings.contains(&p.id)
            || s.holding_trade_summaries
                .get(&p.id)
                .is_some_and(|sum| sum.account != c.account)
            || s.option_contracts
                .values()
                .any(|o| o.underlying_id == p.id && o.account != c.account),
        "期权必须关联同账户、同币种且交易链正常的股票"
    );
    Ok(())
}
fn same_contract(a: &om::OptionContract, b: &om::OptionContract) -> bool {
    a.underlying_id == b.underlying_id
        && a.account == b.account
        && a.option_type == b.option_type
        && a.side == b.side
        && a.expires_on == b.expires_on
        && Decimal::from_str_exact(&a.strike).ok() == Decimal::from_str_exact(&b.strike).ok()
        && Decimal::from_str_exact(&a.multiplier).ok()
            == Decimal::from_str_exact(&b.multiplier).ok()
}
pub(super) fn create(
    conn: &Connection,
    s: &Snapshot,
    id: &str,
    c: &om::OptionContract,
    currency: &str,
    account: &str,
    op_id: &str,
) -> AppResult<()> {
    guard_parent(s, c, currency)?;
    reject!(account.trim() != c.account, "期权成交账户与合约账户不一致");
    reject!(
        s.option_contracts.values().any(|o| same_contract(o, c)),
        Conflict,
        "该期权合约已有记录，请在原合约追加成交"
    );
    super::financial::journal(
        conn,
        id,
        "option.create",
        &Option::<om::OptionContract>::None,
        c,
        "0",
        ("创建股票关联期权合约", Some(op_id)),
    )?;
    conn.execute(
        "INSERT INTO holding_options(holding_id,underlying_id,payload) VALUES ($1,$2,$3)",
        params![id, c.underlying_id, serde_json::to_string(c)?],
    )?;
    Ok(())
}
pub(super) fn validate(conn: &Connection) -> AppResult<()> {
    let s = Database::snapshot_on(conn)?;
    for (id, parent) in conn.query_rows::<(String, String)>(
        "SELECT holding_id,underlying_id FROM holding_options",
        [],
    )? {
        let c = &s.option_contracts[&id];
        let ccy = &s
            .holdings
            .iter()
            .find(|h| h.id == id)
            .ok_or_else(|| AppError::Validation("期权持仓不存在".into()))?
            .currency;
        guard_parent(&s, c, ccy)?;
        reject!(
            s.option_contracts
                .iter()
                .any(|(o, cand)| o != &id && same_contract(c, cand)),
            "备份含重复期权合约"
        );
        reject!(
            c.underlying_id != parent
                || s.corporate_actions.iter().any(|a| a.holding_id == id)
                || s.holding_valuations.iter().any(|v| v.holding_id == id),
            "期权关联或估值来源无效"
        );
    }
    for h in &s.holdings {
        reject!(
            (h.asset_class == "期权") != s.option_contracts.contains_key(&h.id),
            "期权持仓缺少有效的标的合约关联"
        );
        if h.asset_class == "期权" {
            let v = super::amounts::read(conn, &h.id)?
                .ok_or_else(|| AppError::Validation("期权缺少精确估值".into()))?;
            let q = crate::models::decimal::parse(v.quantity.as_deref().unwrap_or(""))?;
            let p = crate::models::decimal::parse(v.current_price.as_deref().unwrap_or(""))?;
            let mv = Decimal::from_str_exact(&v.market_value)
                .map_err(|_| AppError::Validation("期权市值无效".into()))?;
            reject!(
                om::text(s.option_contracts[&h.id].value(q, p)?) != om::text(mv),
                "期权市值与张数、权利金、合约乘数不一致"
            );
        }
    }
    Ok(())
}
pub(super) fn totals(
    s: &Snapshot,
    acc: &crate::models::accounting::AccountingSnapshot,
) -> AppResult<BTreeMap<String, om::StockOptionTotals>> {
    let dec = |v: &str| {
        Decimal::from_str_exact(v).map_err(|_| AppError::Validation("期权汇总金额无效".into()))
    };
    let mut out = BTreeMap::new();
    for c in s.option_contracts.values() {
        let parent = &c.underlying_id;
        if out.contains_key(parent) {
            continue;
        }
        let stock = acc
            .holdings
            .get(parent)
            .ok_or_else(|| AppError::Validation("期权标的不存在".into()))?;
        let (mut mkt, mut basis, mut settled, mut unreal, mut usable, mut open) = (
            dec(&stock.amounts.market_value)?,
            dec(&stock.amounts.cost_basis)?,
            Decimal::ZERO,
            Decimal::ZERO,
            stock.usable,
            0,
        );
        for (id, _) in s
            .option_contracts
            .iter()
            .filter(|(_, o)| &o.underlying_id == parent)
        {
            let h = acc
                .holdings
                .get(id)
                .ok_or_else(|| AppError::Validation("期权持仓不存在".into()))?;
            mkt = om::checked(mkt.checked_add(dec(&h.amounts.market_value)?))?;
            basis = om::checked(basis.checked_add(dec(&h.amounts.cost_basis)?))?;
            settled =
                om::checked(settled.checked_add(dec(h.settled_profit.as_deref().unwrap_or("0"))?))?;
            unreal = om::checked(
                unreal.checked_add(dec(h.unrealized_profit.as_deref().unwrap_or("0"))?),
            )?;
            usable &= h.usable;
            open += usize::from(h.amounts.quantity.as_deref().is_some_and(|q| q != "0"));
        }
        let zero_anchor = stock.amounts.quantity.as_deref() == Some("0")
            && dec(&stock.amounts.cost_basis)?.is_zero();
        out.insert(
            parent.clone(),
            om::StockOptionTotals {
                market_value: om::text(mkt),
                cost_basis: om::text(basis),
                unrealized_profit: stock
                    .unrealized_profit
                    .as_deref()
                    .or(zero_anchor.then_some("0"))
                    .map(|v| Ok::<_, AppError>(om::text(om::checked(dec(v)?.checked_add(unreal))?)))
                    .transpose()?,
                settled_profit: Some(om::text(om::checked(
                    dec(stock.settled_profit.as_deref().unwrap_or("0"))?.checked_add(settled),
                )?)),
                option_settled_profit: om::text(settled),
                option_unrealized_profit: om::text(unreal),
                usable,
                open_contracts: open,
            },
        );
    }
    Ok(out)
}
impl Database {
    pub fn update_option_price(
        &self,
        id: &str,
        input: &om::OptionPriceInput,
    ) -> AppResult<Snapshot> {
        Uuid::parse_str(&input.request_id)
            .map_err(|_| AppError::Validation("请求编号无效".into()))?;
        let price = crate::models::decimal::parse(&input.price)?;
        let day = chrono::NaiveDate::parse_from_str(&input.observed_on, "%Y-%m-%d")
            .map_err(|_| AppError::Validation("估值日期无效".into()))?;
        reject!(
            day.to_string() != input.observed_on
                || input.observed_on > crate::models::market::today(),
            "期权估值日期无效或晚于今天"
        );
        super::financial::run_op(
            self,
            "option.price",
            &input.request_id,
            &(id, input),
            |tx, before, op_id| {
                let c = before
                    .option_contracts
                    .get(id)
                    .ok_or_else(|| AppError::Validation("期权合约不存在".into()))?;
                reject!(
                    before.holding_revisions.get(id) != Some(&input.expected_revision),
                    Conflict,
                    "期权已变化，请刷新后重新核对"
                );
                reject!(
                    before.cleared_trade_holdings.iter().any(|h| h == id),
                    "期权交易链已隔离，请先修复"
                );
                reject!(
                    input.observed_on > c.expires_on,
                    "到期后的合约请先核对交割或记录到期作废"
                );
                let mut amounts = super::amounts::read(tx, id)?
                    .ok_or_else(|| AppError::Validation("期权缺少精确估值".into()))?;
                let original = amounts.clone();
                let q = crate::models::decimal::parse(amounts.quantity.as_deref().unwrap_or("0"))?;
                let market = c.value(q, price)?;
                (
                    amounts.current_price,
                    amounts.market_value,
                    amounts.price_status,
                ) = (Some(om::text(price)), om::text(market), "manual".into());
                super::amounts::put(tx, id, &amounts)?;
                tx.execute("UPDATE holdings SET current_price=$2,market_value=$3,valuation_date=$4,updated_at=$5 WHERE id=$1",
                params![id, price.to_f64().unwrap(), market.to_f64().unwrap(), input.observed_on, Utc::now().to_rfc3339()])?;
                super::financial::journal(
                    tx,
                    id,
                    "option.price",
                    &original,
                    &amounts,
                    "0",
                    ("按券商期权报价核对权利金", Some(op_id)),
                )?;
                Ok(true)
            },
        )
    }
}
