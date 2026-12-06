use crate::storage::{params, Connection};
use crate::{db::Database, models::portfolio as pm, AppError, AppResult};
use chrono::Utc;
use rust_decimal::{prelude::ToPrimitive, Decimal};
use std::collections::{BTreeMap, HashSet};
use uuid::Uuid;
fn invalid(s: &str) -> AppError {
    AppError::Validation(s.into())
}
fn number(s: &str) -> AppResult<Decimal> {
    reject!(
        s.is_empty() || s.len() > 32 || !s.bytes().all(|c| c.is_ascii_digit() || c == b'.'),
        "数量和金额须为普通十进制数，最多 8 位小数"
    );
    let n = Decimal::from_str_exact(s).map_err(|_| invalid("数量或金额格式无效"))?;
    reject!(
        n.scale() > 8 || n < Decimal::ZERO || n > Decimal::from(1_000_000_000_000_000_i64),
        "数量或金额超出范围，最多 8 位小数"
    );
    Ok(n)
}
fn dec_f64(s: &str) -> f64 {
    Decimal::from_str_exact(s).unwrap().to_f64().unwrap()
}
fn text(n: Decimal) -> String {
    n.normalize().to_string()
}
fn checked(n: Option<Decimal>) -> AppResult<Decimal> {
    n.filter(|n| n.abs() <= Decimal::from(1_000_000_000_000_000_i64))
        .ok_or_else(|| invalid("累计数量或金额超过允许范围"))
}
fn values(t: &pm::HoldingTrade) -> AppResult<[Decimal; 5]> {
    Ok([
        number(&t.quantity)?,
        number(&t.price)?,
        number(&t.gross_amount)?,
        number(&t.fees)?,
        number(&t.taxes)?,
    ])
}
pub(super) fn validate(
    t: &pm::HoldingTrade,
    option: Option<&crate::models::options::OptionContract>,
) -> AppResult<()> {
    Uuid::parse_str(&t.id).map_err(|_| invalid("交易请求编号无效"))?;
    let date = chrono::NaiveDate::parse_from_str(&t.occurred_on, "%Y-%m-%d")
        .map_err(|_| invalid("交易日期无效"))?;
    reject!(
        date.to_string() != t.occurred_on || t.occurred_on > crate::models::market::today(),
        "交易日期不能晚于今天"
    );
    chrono::DateTime::parse_from_rfc3339(&t.created_at).map_err(|_| invalid("交易创建时间无效"))?;
    chrono::DateTime::parse_from_rfc3339(&t.updated_at).map_err(|_| invalid("交易更新时间无效"))?;
    super::validation::validate_currency(&t.currency)?;
    reject!(
        t.sequence == 0
            || t.sequence > 1_000_000
            || t.account.trim().is_empty()
            || t.account != t.account.trim()
            || t.account.chars().count() > 120
            || t.external_id.chars().count() > 200
            || t.note.chars().count() > 2000,
        "请核对账户、同日成交顺序或说明长度"
    );
    let [q, p, gross, fees, taxes] = values(t)?;
    reject!(
        gross <= Decimal::ZERO && !(option.is_some() && t.kind == pm::TradeKind::Expire),
        "成交金额或税前分红须大于零"
    );
    match t.kind {
        pm::TradeKind::Buy | pm::TradeKind::Sell if q > Decimal::ZERO && p > Decimal::ZERO => {
            let mult = option
                .map(|c| number(&c.multiplier))
                .transpose()?
                .unwrap_or(Decimal::ONE);
            let computed = checked(q.checked_mul(p).and_then(|v| v.checked_mul(mult)))?;
            let tol = if t.currency == "JPY" {
                Decimal::ONE
            } else {
                Decimal::new(1, 2)
            };
            reject!(
                (computed - gross).abs() > tol,
                "成交金额与数量 × 单价不一致，请按券商成交单核对"
            );
        }
        pm::TradeKind::Expire
            if option.is_some() && q > Decimal::ZERO && p.is_zero() && gross.is_zero() => {}
        pm::TradeKind::Expire => {
            return Err(invalid(
                "到期作废只适用于期权，张数须大于零且权利金和成交额为零",
            ))
        }
        pm::TradeKind::Dividend if q.is_zero() && p.is_zero() => {}
        pm::TradeKind::Buy | pm::TradeKind::Sell => {
            return Err(invalid("买入和卖出须填写大于零的成交数量和单价"))
        }
        pm::TradeKind::Dividend => return Err(invalid("分红不填写成交数量和单价")),
    }
    checked(gross.checked_add(fees).and_then(|n| n.checked_add(taxes)))?;
    Ok(())
}
pub(super) fn load(conn: &Connection) -> AppResult<Vec<pm::HoldingTrade>> {
    conn.query_json_vec("SELECT payload FROM holding_trades WHERE holding_id NOT IN (SELECT holding_id FROM trading_quarantine) ORDER BY created_at, id", [])
}
pub(super) fn split_ratio(split: &crate::models::market::quotes::SplitEvent) -> AppResult<Decimal> {
    split_value(Decimal::ONE, split)
}
pub(super) fn split_value(
    quantity: Decimal,
    split: &crate::models::market::quotes::SplitEvent,
) -> AppResult<Decimal> {
    let (num, den) = (number(&split.numerator)?, number(&split.denominator)?);
    reject!(
        num.is_zero()
            || den.is_zero()
            || chrono::NaiveDate::parse_from_str(&split.effective_on, "%Y-%m-%d").is_err()
            || split.effective_on > crate::models::market::today(),
        "公司行动日期或比例无效"
    );
    checked(quantity.checked_mul(num).and_then(|q| q.checked_div(den)))
}
pub(super) fn split_quantity(
    quantity: Decimal,
    split: &crate::models::market::quotes::SplitEvent,
) -> AppResult<Decimal> {
    let result = split_value(quantity, split)?;
    reject!(
        result.normalize().scale() > 8,
        "公司行动产生零碎股或超过 8 位小数，请核对零碎股现金结算，不能自动取整"
    );
    Ok(result)
}
pub(super) fn position_with_splits(
    trades: &[pm::HoldingTrade],
    splits: &[crate::models::market::quotes::SplitEvent],
) -> AppResult<pm::HoldingTradeSummary> {
    let mut ordered: Vec<_> = trades.iter().collect();
    ordered.sort_by(|a, b| (&a.occurred_on, a.sequence).cmp(&(&b.occurred_on, b.sequence)));
    let (mut ids, mut seqs, mut idents) = (HashSet::new(), HashSet::new(), HashSet::new());
    let [mut qty, mut basis, mut realized, mut divs, mut fees_t, mut taxes_t, mut cash] =
        [Decimal::ZERO; 7];
    let (mut result, mut bought) = (pm::HoldingTradeSummary::default(), false);
    let mut splits: Vec<_> = splits.iter().collect();
    splits.sort_by_key(|s| &s.effective_on);
    let mut splits = splits.into_iter().peekable();
    for t in ordered {
        while splits
            .peek()
            .is_some_and(|s| s.effective_on <= t.occurred_on)
        {
            qty = split_quantity(qty, splits.next().unwrap())?;
        }
        validate(t, None)?;
        let first = trades.first().unwrap();
        reject!(
            t.holding_id != first.holding_id
                || t.currency != first.currency
                || t.account != first.account,
            "每个持仓只对应同一账户、同一证券和同一币种"
        );
        reject!(
            !ids.insert(&t.id) || !seqs.insert((&t.occurred_on, t.sequence)),
            "交易编号或同日成交顺序重复"
        );
        reject!(
            !t.external_id.is_empty() && !idents.insert((&t.account, &t.external_id)),
            Conflict,
            "同一账户的成交编号已存在"
        );
        let [q, _, gross, fees, taxes] = values(t)?;
        let expenses = fees + taxes;
        let flow = match t.kind {
            pm::TradeKind::Expire => return Err(invalid("股票不能记录期权到期")),
            pm::TradeKind::Buy => {
                bought = true;
                qty = checked(qty.checked_add(q))?;
                basis = checked(
                    basis
                        .checked_add(gross)
                        .and_then(|n| n.checked_add(expenses)),
                )?;
                -(gross + expenses)
            }
            pm::TradeKind::Sell => {
                reject!(
                    q > qty,
                    format!(
                        "{} 第 {} 笔卖出超过当时持仓 {}，请先补全此前买入",
                        t.occurred_on,
                        t.sequence,
                        text(qty)
                    )
                );
                let sold = if q == qty {
                    basis
                } else {
                    checked(q.checked_div(qty).and_then(|f| basis.checked_mul(f)))?
                };
                let profit = gross - expenses - sold;
                realized = checked(realized.checked_add(profit))?;
                result.profits.insert(t.id.clone(), text(profit));
                qty -= q;
                basis = if qty.is_zero() {
                    Decimal::ZERO
                } else {
                    basis - sold
                };
                gross - expenses
            }
            pm::TradeKind::Dividend => {
                reject!(!bought, "现金分红前须有该账户证券的买入记录");
                let f = gross - expenses;
                divs = checked(divs.checked_add(f))?;
                f
            }
        };
        cash = checked(cash.checked_add(flow))?;
        fees_t = checked(fees_t.checked_add(fees))?;
        taxes_t = checked(taxes_t.checked_add(taxes))?;
        result.cash_flows.insert(t.id.clone(), text(flow));
        result.account = t.account.clone();
    }
    for s in splits {
        qty = split_quantity(qty, s)?;
    }
    result.quantity = text(qty);
    result.cost_basis = text(basis);
    result.average_cost = text(if qty.is_zero() {
        Decimal::ZERO
    } else {
        checked(basis.checked_div(qty))?
    });
    result.realized_profit = text(realized);
    result.dividend_income = text(divs);
    result.settled_profit = text(checked(realized.checked_add(divs))?);
    result.total_fees = text(fees_t);
    result.total_taxes = text(taxes_t);
    result.net_cash_flow = text(cash);
    Ok(result)
}
pub(super) fn summaries_with_loaded(
    trades: &[pm::HoldingTrade],
    option_contracts: &BTreeMap<String, crate::models::options::OptionContract>,
    corporate_actions: &[pm::CorporateActionRecord],
) -> AppResult<BTreeMap<String, pm::HoldingTradeSummary>> {
    let (mut groups, mut idents) = (
        BTreeMap::<String, Vec<pm::HoldingTrade>>::new(),
        HashSet::new(),
    );
    for t in trades {
        reject!(
            !t.external_id.is_empty() && !idents.insert((&t.account, &t.external_id)),
            Conflict,
            "同一账户的成交编号已存在"
        );
        groups
            .entry(t.holding_id.clone())
            .or_default()
            .push(t.clone());
    }
    groups
        .into_iter()
        .map(|(id, rows)| {
            Ok((
                id.clone(),
                super::corporate::position_with_loaded(
                    option_contracts.get(&id),
                    corporate_actions,
                    &id,
                    &rows,
                )?,
            ))
        })
        .collect()
}
pub(super) fn guard_edit(
    conn: &Connection,
    id: &str,
    input: &mut pm::HoldingInput,
) -> AppResult<bool> {
    let s = Database::snapshot_on(conn)?;
    reject!(
        s.cleared_trade_holdings.iter().any(|item| item == id),
        "交易链已隔离，请先修复原始记录"
    );
    if s.holding_trade_summaries.contains_key(id) {
        let h = s.holdings.iter().find(|h| h.id == id).unwrap();
        let same = |a: f64, b: f64| {
            a.is_finite() && b.is_finite() && (a - b).abs() <= 4.0 * f64::EPSILON * a.abs().max(1.0)
        };
        let same_opt = |a: Option<f64>, b: Option<f64>| {
            a.zip(b)
                .map_or(a.is_none() && b.is_none(), |(a, b)| same(a, b))
        };
        reject!(
            !same_opt(h.quantity, input.quantity)
                || !same_opt(h.cost_price, input.cost_price)
                || !same(h.cost_basis, input.cost_basis)
                || h.currency != input.currency.trim().to_ascii_uppercase()
                || h.asset_class != input.asset_class,
            "交易持仓的数量、成本、币种和资产类别由真实成交管理，请编辑交易"
        );
        (input.quantity, input.cost_price, input.cost_basis) =
            (h.quantity, h.cost_price, h.cost_basis);
        return Ok(true);
    }
    Ok(false)
}
pub(super) fn rebuild(
    conn: &Connection,
    h: &pm::Holding,
    s: &pm::HoldingTradeSummary,
) -> AppResult<()> {
    let (qty, basis, cost_price) = (
        number(&s.quantity)?.to_f64().unwrap(),
        dec_f64(&s.cost_basis),
        dec_f64(&s.average_cost),
    );
    let exact = super::amounts::rebuild(conn, h, s)?;
    let price = Decimal::from_str_exact(exact.current_price.as_deref().unwrap())
        .map_err(|_| invalid("价格无效"))?
        .to_f64()
        .unwrap();
    let mv = Decimal::from_str_exact(&exact.market_value)
        .map_err(|_| invalid("市值无效"))?
        .to_f64()
        .unwrap();
    reject!(!mv.is_finite() || mv > 1e15, "持仓市值超过允许范围");
    conn.execute("UPDATE holdings SET quantity=$2,cost_basis=$3,cost_price=$4,market_value=$5,current_price=$6,updated_at=$7 WHERE id=$1",
        params![h.id, qty, basis, cost_price, mv, price, Utc::now().to_rfc3339()])?;
    conn.execute(
        "DELETE FROM holding_valuations WHERE holding_id=$1",
        [&h.id],
    )?;
    super::fx::apply_holdings(conn)
}
impl Database {
    pub fn delete_holding_trade(
        &self,
        id: &str,
        input: &pm::HoldingTradeDeleteInput,
    ) -> AppResult<pm::Snapshot> {
        super::financial::run_op(self, "delete", id, input, |tx, before, op_id| {
            reject!(
                tx.query_row("SELECT EXISTS(SELECT 1 FROM holding_trades t JOIN trading_quarantine q ON q.holding_id=t.holding_id WHERE t.id=$1)", [id], |r| r.get::<_, bool>(0))?,
                "交易链已隔离，请先预览修复，原始记录不能直接删除"
            );
            let Some(trade) = before.holding_trades.iter().find(|t| t.id == id) else {
                return Ok(false);
            };
            let h = before
                .holdings
                .iter()
                .find(|h| h.id == trade.holding_id)
                .ok_or_else(|| invalid("交易对应持仓不存在"))?;
            reject!(
                before.holding_revisions.get(&h.id) != Some(&input.expected_revision),
                Conflict,
                "持仓已更新，请刷新并核对后重新删除"
            );
            let chain: Vec<_> = before
                .holding_trades
                .iter()
                .filter(|t| t.holding_id == h.id && t.id != id)
                .cloned()
                .collect();
            let summary = super::corporate::position(tx, &h.id, &chain).map_err(|e| match e {
                AppError::Validation(m) => invalid(&format!(
                    "无法删除这笔交易：{m}；请先编辑或删除依赖它的后续交易"
                )),
                other => other,
            })?;
            super::financial::journal(
                tx,
                &h.id,
                "trade.delete",
                trade,
                &Option::<pm::HoldingTrade>::None,
                "0",
                ("用户删除交易", Some(op_id)),
            )?;
            tx.execute("DELETE FROM holding_trades WHERE id=$1", [id])?;
            rebuild(tx, h, &summary)?;
            Ok(true)
        })
    }
    pub fn save_holding_trade(&self, input: &pm::HoldingTradeInput) -> AppResult<pm::Snapshot> {
        self.write_holding_trade(
            false,
            super::financial::operation("create", &input.request_id, input)?,
            input,
        )
    }
    pub fn update_holding_trade(
        &self,
        id: &str,
        input: &pm::HoldingTradeUpdateInput,
    ) -> AppResult<pm::Snapshot> {
        let op = super::financial::operation("edit", id, input)?;
        let req = pm::HoldingTradeInput {
            request_id: id.into(),
            holding_id: String::new(),
            expected_revision: Some(input.expected_revision.clone()),
            new_holding: None,
            kind: input.kind,
            occurred_on: input.occurred_on.clone(),
            sequence: input.sequence,
            quantity: input.quantity.clone(),
            price: input.price.clone(),
            gross_amount: input.gross_amount.clone(),
            fees: input.fees.clone(),
            taxes: input.taxes.clone(),
            account: input.account.clone(),
            external_id: input.external_id.clone(),
            note: input.note.clone(),
        };
        self.write_holding_trade(true, op, &req)
    }
    fn write_holding_trade(
        &self,
        is_edit: bool,
        op: (String, String),
        input: &pm::HoldingTradeInput,
    ) -> AppResult<pm::Snapshot> {
        super::financial::run_op_with(self, op, |tx, before, op_id| {
            let original = before
                .holding_trades
                .iter()
                .find(|t| t.id == input.request_id);
            reject!(is_edit && original.is_none(), NotFound, "找不到交易记录");
            let now = Utc::now().to_rfc3339();
            let h = if let Some(t) = original {
                before
                    .holdings
                    .iter()
                    .find(|h| h.id == t.holding_id)
                    .cloned()
                    .ok_or_else(|| invalid("交易对应持仓不存在"))?
            } else if let Some(h) = &input.new_holding {
                let open_kind = h.option.as_ref().map_or(pm::TradeKind::Buy, |c| {
                    if c.side == crate::models::options::OptionSide::Short {
                        pm::TradeKind::Sell
                    } else {
                        pm::TradeKind::Buy
                    }
                });
                reject!(
                    !input.holding_id.is_empty() || input.kind != open_kind,
                    "新证券须从真实开仓开始；股票和多头期权买入，空头期权卖出"
                );
                super::validation::validate_currency(&h.currency)?;
                reject!(
                    h.name.trim().is_empty()
                        || h.name.chars().count() > 200
                        || h.symbol.chars().count() > 80
                        || !["股票", "基金", "债券", "黄金", "其他", "期权"]
                            .contains(&h.asset_class.as_str())
                        || (h.asset_class == "期权") != h.option.is_some(),
                    "请核对证券名称、代码和资产类别"
                );
                let ccy = h.currency.trim().to_ascii_uppercase();
                reject!(
                    h.option.is_none()
                        && before.holdings.iter().any(|e| {
                            e.currency == ccy
                                && e.asset_class == h.asset_class
                                && (before.cleared_trade_holdings.contains(&e.id)
                                    || before
                                        .holding_trade_summaries
                                        .get(&e.id)
                                        .is_some_and(|s| s.account == input.account.trim()))
                                && if h.symbol.trim().is_empty() {
                                    e.symbol.is_empty() && e.name == h.name.trim()
                                } else {
                                    e.symbol.eq_ignore_ascii_case(h.symbol.trim())
                                }
                        }),
                    Conflict,
                    "该账户证券已有交易持仓，请在原持仓的交易明细里追加成交"
                );
                let id = Uuid::new_v4().to_string();
                tx.execute("INSERT INTO holdings(id,symbol,name,asset_class,market_value,cost_basis,target_pct,currency,fx_rate_to_base,valuation_date,fx_rate_source,fx_rate_observed_on,created_at,updated_at,quantity,current_price) VALUES ($1,$2,$3,$4,0,0,0,$5,NULL,$6,'','',$7,$7,0,$8)",
                    params![id, h.symbol.trim(), h.name.trim(), h.asset_class, ccy, crate::models::market::today(), now, number(input.price.trim())?.to_f64().unwrap()])?;
                if let Some(contract) = &h.option {
                    super::options::create(tx, before, &id, contract, &ccy, &input.account, op_id)?;
                }
                Database::snapshot_on(tx)?
                    .holdings
                    .into_iter()
                    .find(|h| h.id == id)
                    .unwrap()
            } else {
                before
                    .holdings
                    .iter()
                    .find(|h| h.id == input.holding_id)
                    .cloned()
                    .ok_or_else(|| invalid("请选择交易对应的证券持仓"))?
            };
            reject!(h.asset_class == "现金", "现金账户不能录入证券交易");
            reject!(
                before.cleared_trade_holdings.contains(&h.id),
                "交易链已隔离，请先预览并修复原始记录；不能重新录入导致重复结算"
            );
            reject!(
                before
                    .corporate_actions
                    .iter()
                    .any(|a| a.holding_id == h.id && !a.applied && !a.dismissed),
                "存在待确认公司行动，请先核对数量与成本调整"
            );
            let mut trade = pm::HoldingTrade {
                id: input.request_id.clone(),
                holding_id: h.id.clone(),
                kind: input.kind,
                occurred_on: input.occurred_on.trim().into(),
                sequence: input.sequence,
                quantity: text(number(input.quantity.trim())?),
                price: text(number(input.price.trim())?),
                gross_amount: text(number(input.gross_amount.trim())?),
                fees: text(number(input.fees.trim())?),
                taxes: text(number(input.taxes.trim())?),
                currency: h.currency.clone(),
                account: input.account.trim().into(),
                external_id: input.external_id.trim().into(),
                note: input.note.trim().into(),
                created_at: original.map_or_else(|| now.clone(), |t| t.created_at.clone()),
                updated_at: original.map_or_else(|| now.clone(), |t| t.updated_at.clone()),
            };
            validate(&trade, super::options::get(tx, &h.id)?.as_ref())?;
            reject!(
                before
                    .option_contracts
                    .values()
                    .any(|c| c.underlying_id == h.id && c.account != trade.account),
                "股票成交账户必须与关联期权一致"
            );
            if let Some(old) = original {
                reject!(
                    !is_edit
                        && ((!input.holding_id.is_empty() && input.holding_id != h.id)
                            || input.new_holding.as_ref().is_some_and(|n| {
                                n.name.trim() != h.name
                                    || n.symbol.trim() != h.symbol
                                    || n.asset_class != h.asset_class
                                    || n.currency.trim().to_ascii_uppercase() != h.currency
                            })),
                    Conflict,
                    "请求编号已用于另一笔交易"
                );
                if &trade == old {
                    return Ok(false);
                }
                reject!(!is_edit, Conflict, "请求编号已用于另一笔交易");
            }
            reject!(
                (is_edit || input.new_holding.is_none())
                    && before.holding_revisions.get(&h.id) != input.expected_revision.as_ref(),
                Conflict,
                "持仓已更新，请刷新并核对后重新填写"
            );
            reject!(
                !trade.external_id.is_empty()
                    && before.holding_trades.iter().any(|t| t.id != trade.id
                        && t.account == trade.account
                        && t.external_id == trade.external_id),
                Conflict,
                "同一账户的成交编号已存在"
            );
            trade.updated_at = now;
            let mut chain: Vec<_> = before
                .holding_trades
                .iter()
                .filter(|t| t.holding_id == h.id && t.id != trade.id)
                .cloned()
                .collect();
            chain.push(trade.clone());
            let summary = super::corporate::position(tx, &h.id, &chain)?;
            let reason = if !trade.note.is_empty() {
                &trade.note
            } else if is_edit {
                "用户更正原记录"
            } else {
                "用户新增成交"
            };
            super::financial::journal(
                tx,
                &h.id,
                if is_edit {
                    "trade.edit"
                } else {
                    "trade.create"
                },
                &original,
                &trade,
                "0",
                (reason, Some(op_id)),
            )?;
            tx.execute("INSERT INTO holding_trades(id,holding_id,payload,created_at) VALUES ($1,$2,$3,$4) ON CONFLICT(id) DO UPDATE SET payload=excluded.payload",
                params![trade.id, h.id, serde_json::to_string(&trade)?, trade.created_at])?;
            rebuild(tx, &h, &summary)?;
            Ok(true)
        })
    }
}
pub(super) fn validate_stored(conn: &Connection) -> AppResult<()> {
    let s = Database::snapshot_on(conn)?;
    for t in &s.holding_trades {
        reject!(
            !s.holdings.iter().any(|h| h.id == t.holding_id
                && h.currency == t.currency
                && h.asset_class != "现金"),
            "交易的证券关联或币种无效"
        );
    }
    let near = |a: f64, b: f64| (a - b).abs() <= 1e-8_f64.max(b.abs() * 1e-10);
    for h in &s.holdings {
        let Some(sum) = s.holding_trade_summaries.get(&h.id) else {
            continue;
        };
        reject!(
            !h.quantity
                .is_some_and(|n| near(n, number(&sum.quantity).unwrap().to_f64().unwrap()))
                || !near(h.cost_basis, dec_f64(&sum.cost_basis))
                || !h
                    .cost_price
                    .is_some_and(|n| near(n, dec_f64(&sum.average_cost))),
            "持仓数量和成本与成交明细不一致"
        );
    }
    for (id, holding_id, payload, created_at) in conn
        .query_rows::<(String, String, String, String)>(
            "SELECT id,holding_id,payload,created_at FROM holding_trades",
            [],
        )?
    {
        if s.cleared_trade_holdings.contains(&holding_id) {
            continue;
        }
        let t: pm::HoldingTrade = serde_json::from_str(&payload)?;
        reject!(
            t.id != id || t.holding_id != holding_id || t.created_at != created_at,
            "交易字段与数据库记录不一致"
        );
    }
    for holding_id in &s.cleared_trade_holdings {
        let raw: String = conn.query_row(
            "SELECT payload FROM trading_quarantine WHERE holding_id=$1",
            [holding_id],
            |r| r.get(0),
        )?;
        let original: Vec<serde_json::Value> = serde_json::from_str(&raw)?;
        let actual = conn.query_rows::<(String, String, String)>(
            "SELECT id,payload,created_at FROM holding_trades WHERE holding_id=$1 ORDER BY id",
            [holding_id],
        )?;
        let req = |r: &serde_json::Value, k: &str, m: &str| {
            r[k].as_str().ok_or_else(|| invalid(m)).map(str::to_owned)
        };
        let mut original = original
            .into_iter()
            .map(|r| {
                reject!(
                    r["holdingId"].as_str() != Some(holding_id.as_str()),
                    "隔离原文关联不一致"
                );
                Ok((
                    req(&r, "id", "隔离编号缺失")?,
                    req(&r, "payload", "隔离原文缺失")?,
                    req(&r, "createdAt", "隔离时间缺失")?,
                ))
            })
            .collect::<AppResult<Vec<_>>>()?;
        original.sort();
        reject!(
            original.is_empty() || original != actual,
            "隔离证据与原始行不一致，不能恢复"
        );
    }
    Ok(())
}
pub(super) fn quarantine_invalid(conn: &Connection) -> AppResult<()> {
    let rows = conn.query_rows::<(String, String, String, String)>(
        "SELECT id,holding_id,payload,created_at FROM holding_trades",
        [],
    )?;
    let (mut groups, mut raw, mut invalid_ids, mut idents) = (
        BTreeMap::<String, Vec<pm::HoldingTrade>>::new(),
        BTreeMap::<String, Vec<serde_json::Value>>::new(),
        HashSet::new(),
        BTreeMap::<(String, String), HashSet<String>>::new(),
    );
    for (id, holding_id, payload, created_at) in rows {
        raw.entry(holding_id.clone()).or_default().push(serde_json::json!({"id":id,"holdingId":holding_id,"payload":payload,"createdAt":created_at}));
        match serde_json::from_str::<pm::HoldingTrade>(&payload) {
            Ok(t) if t.id == id && t.holding_id == holding_id && t.created_at == created_at => {
                if !t.external_id.is_empty() {
                    idents
                        .entry((t.account.clone(), t.external_id.clone()))
                        .or_default()
                        .insert(holding_id.clone());
                }
                groups.entry(holding_id).or_default().push(t);
            }
            _ => {
                invalid_ids.insert(holding_id);
            }
        }
    }
    for ids in idents.values().filter(|ids| ids.len() > 1) {
        invalid_ids.extend(ids.iter().cloned());
    }
    for (id, trades) in &groups {
        let matching = conn.query_row(
            "SELECT currency,asset_class FROM holdings WHERE id=$1",
            [id],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        );
        if super::corporate::position(conn, id, trades).is_err()
            || !matching
                .is_ok_and(|(c, cls)| cls != "现金" && trades.iter().all(|t| t.currency == c))
        {
            invalid_ids.insert(id.clone());
        }
    }
    for id in invalid_ids {
        conn.execute(
            "INSERT INTO trading_quarantine(holding_id,payload,reason,created_at) VALUES ($1,$2,$3,$4) ON CONFLICT(holding_id) DO NOTHING",
            params![id, serde_json::to_string(&raw[&id])?, "原始交易格式、关联或交易链校验失败；数据已保留，请预览修复后恢复计算", Utc::now().to_rfc3339()],
        )?;
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn first() -> pm::HoldingTradeInput {
        serde_json::from_value(json!({
            "requestId": Uuid::new_v4().to_string(),
            "newHolding": {"name": "示例股", "symbol": "600036.SS", "assetClass": "股票", "currency": "CNY"},
            "kind": "buy", "occurredOn": "2026-01-01", "sequence": 1,
            "quantity": "10", "price": "10", "grossAmount": "100", "fees": "1", "taxes": "0", "account": "华泰"
        })).unwrap()
    }
    fn next(
        s: &pm::Snapshot,
        kind: &str,
        q: &str,
        p: &str,
        date: &str,
        gross: Option<&str>,
    ) -> pm::HoldingTradeInput {
        let h = s.holdings.iter().find(|h| h.asset_class != "现金").unwrap();
        let g = gross.map(str::to_owned).unwrap_or_else(|| {
            (crate::models::decimal::parse(q).unwrap() * crate::models::decimal::parse(p).unwrap())
                .normalize()
                .to_string()
        });
        serde_json::from_value(json!({
            "requestId": Uuid::new_v4().to_string(), "holdingId": h.id, "expectedRevision": s.holding_revisions[&h.id],
            "kind": kind, "occurredOn": date, "sequence": 1, "quantity": q, "price": p, "grossAmount": g, "fees": "0", "taxes": "0", "account": "华泰"
        })).unwrap()
    }
    #[test]
    fn trades_keep_deposits_independent_replay_edits_and_reject_oversells() {
        let db = Database::test();
        super::super::cash::fund(&db, "CNY");
        let buy = first();
        let s = db.save_holding_trade(&buy).unwrap();
        let cash = |sn: &pm::Snapshot| {
            sn.holdings
                .iter()
                .find(|h| h.asset_class == "现金")
                .map_or(0.0, |h| h.market_value)
        };
        assert_eq!(cash(&s), 10000.0);
        let s = db
            .save_holding_trade(&next(&s, "sell", "5", "12", "2026-01-02", None))
            .unwrap();
        let div = next(&s, "dividend", "0", "0", "2026-01-03", Some("10"));
        let s = db.save_holding_trade(&div).unwrap();
        let hid = s.holding_trades[0].holding_id.clone();
        assert_eq!(
            (
                s.holding_trade_summaries[&hid].quantity.as_str(),
                s.holding_trade_summaries[&hid].dividend_income.as_str(),
                cash(&s)
            ),
            ("5", "10", 10000.0)
        );
        assert!(db
            .save_holding_trade(&next(&s, "sell", "9", "12", "2026-01-04", None))
            .is_err());
        let upd: pm::HoldingTradeUpdateInput = serde_json::from_value(json!({
            "expectedRevision": s.holding_revisions[&hid], "kind": "buy", "occurredOn": "2026-01-01", "sequence": 1,
            "quantity": "10", "price": "10", "grossAmount": "100", "fees": "2", "taxes": "0", "account": "华泰"
        })).unwrap();
        let s = db.update_holding_trade(&buy.request_id, &upd).unwrap();
        assert_eq!(s.holding_trade_summaries[&hid].total_fees, "2");
        let s = db
            .delete_holding_trade(
                &div.request_id,
                &pm::HoldingTradeDeleteInput {
                    expected_revision: s.holding_revisions[&hid].clone(),
                },
            )
            .unwrap();
        assert_eq!(s.holding_trade_summaries[&hid].dividend_income, "0");
    }
}
