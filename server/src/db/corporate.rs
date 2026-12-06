//! Company actions are reviewed facts, separate from immutable broker executions.
use crate::db::Database;
use crate::models::market::quotes::{SecurityPriceQuote as Quote, SplitEvent};
use crate::models::{options::OptionContract, portfolio as pm};
use crate::storage::{params, Connection, OptionalRow};
use crate::{AppError, AppResult as R};
use chrono::Utc;
use rust_decimal::prelude::ToPrimitive;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use uuid::Uuid;
type Rec = pm::CorporateActionRecord;
type Snap = pm::Snapshot;
pub(super) fn load(conn: &Connection) -> R<Vec<Rec>> {
    conn.query_json_vec("SELECT payload FROM corporate_actions ORDER BY id", [])
}
fn load_for_holding(conn: &Connection, id: &str) -> R<Vec<Rec>> {
    conn.query_json_vec(
        "SELECT payload FROM corporate_actions WHERE holding_id=$1 ORDER BY id",
        [id],
    )
}
fn has_split(actions: &[Rec], id: &str, split: &SplitEvent) -> R<bool> {
    let ratio = super::trades::split_ratio(split)?;
    Ok(actions.iter().any(|a| {
        a.holding_id == id
            && !a.dismissed
            && a.split.effective_on == split.effective_on
            && super::trades::split_ratio(&a.split).ok() == Some(ratio)
    }))
}
fn check_dismissed_and_pending(actions: &[Rec], id: &str, q: &Quote) -> R<bool> {
    reject!(
        actions.iter().any(|a| a.holding_id == id
            && a.dismissed
            && !a.user_declared
            && (a.symbol.is_empty() || a.symbol == q.symbol)
            && q.splits.contains(&a.split)),
        "当前行情来源包含已否决的公司行动，请更正证券代码或按实际价格人工核对"
    );
    Ok(actions
        .iter()
        .any(|a| a.holding_id == id && !a.applied && !a.dismissed))
}
pub(super) fn position_with_loaded(
    opt: Option<&OptionContract>,
    actions: &[Rec],
    id: &str,
    trades: &[pm::HoldingTrade],
) -> R<pm::HoldingTradeSummary> {
    if let Some(c) = opt {
        for t in trades {
            super::trades::validate(t, Some(c))?;
        }
        return crate::models::options::position(c, trades);
    }
    let splits: Vec<_> = actions
        .iter()
        .filter(|a| a.holding_id == id && a.applied)
        .map(|a| a.split.clone())
        .collect();
    super::trades::position_with_splits(trades, &splits)
}
pub(super) fn position(
    conn: &Connection,
    id: &str,
    trades: &[pm::HoldingTrade],
) -> R<pm::HoldingTradeSummary> {
    if let Some(c) = super::options::get(conn, id)? {
        return position_with_loaded(Some(&c), &[], id, trades);
    }
    position_with_loaded(None, &load(conn)?, id, trades)
}
pub(super) fn validate(conn: &Connection) -> R<()> {
    let mut applied = HashSet::new();
    for (id, hid, payload) in conn.query_rows::<(String, String, String)>(
        "SELECT id,holding_id,payload FROM corporate_actions",
        [],
    )? {
        let a: Rec = serde_json::from_str(&payload)?;
        let exists = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM holdings WHERE id=$1)",
            [&hid],
            |r| r.get::<_, bool>(0),
        )?;
        reject!(
            id != a.id
                || hid != a.holding_id
                || !exists
                || (a.applied && !applied.insert((hid, a.split.effective_on.clone()))),
            "公司行动关联或同日版本无效"
        );
        super::trades::split_ratio(&a.split)?;
        reject!(a.applied && a.dismissed, "公司行动状态无效");
        if a.user_declared {
            reject!(!a.source_url.is_empty(), "人工公司行动不得伪造来源");
            continue;
        }
        let u = reqwest::Url::parse(&a.source_url)
            .map_err(|_| AppError::Validation("公司行动来源无效".into()))?;
        reject!(
            u.scheme() != "https"
                || !u.username().is_empty()
                || u.password().is_some()
                || !matches!(
                    u.host_str(),
                    Some("query1.finance.yahoo.com" | "query2.finance.yahoo.com")
                ),
            "公司行动来源不是受支持的行情来源"
        );
    }
    Ok(())
}
impl Database {
    pub fn declare_corporate_action(
        &self,
        id: &str,
        input: &pm::ManualCorporateActionInput,
    ) -> R<Snap> {
        Uuid::parse_str(&input.request_id)
            .map_err(|_| AppError::Validation("公司行动请求编号无效".into()))?;
        super::trades::split_ratio(&input.split)?;
        reject!(
            input.reason.trim().is_empty() || input.reason.len() > 2000,
            "请填写券商通知或核对依据"
        );
        super::financial::run_op(
            self,
            "corporate.declare",
            &input.request_id,
            &(id, input),
            |tx, before, op_id| {
                reject!(
                    before.option_contracts.contains_key(id),
                    "期权合约调整须按券商通知核对，不能套用股票拆股"
                );
                let holding = before
                    .holdings
                    .iter()
                    .find(|h| h.id == id)
                    .ok_or_else(|| AppError::NotFound("持仓不存在".into()))?;
                reject!(
                    before.holding_revisions.get(id) != Some(&input.expected_revision),
                    Conflict,
                    "持仓已变化，请重新核对"
                );
                reject!(
                    !before
                        .holding_trades
                        .iter()
                        .any(|t| t.holding_id == id && t.occurred_on < input.split.effective_on)
                        || before.cleared_trade_holdings.contains(&id.to_string()),
                    "公司行动需要生效日前的有效成交链"
                );
                reject!(
                    load(tx)?.iter().any(|a| a.holding_id == id
                        && !a.dismissed
                        && a.split.effective_on == input.split.effective_on),
                    Conflict,
                    "同日已有公司行动，请核对已有记录"
                );
                let action = Rec {
                    id: input.request_id.clone(),
                    holding_id: id.into(),
                    split: input.split.clone(),
                    applied: false,
                    dismissed: false,
                    user_declared: true,
                    symbol: holding.symbol.clone(),
                    source_url: String::new(),
                };
                tx.execute(
                    "INSERT INTO corporate_actions(id,holding_id,payload) VALUES ($1,$2,$3)",
                    params![action.id, id, serde_json::to_string(&action)?],
                )?;
                super::financial::journal(
                    tx,
                    id,
                    "corporate.declare",
                    &Option::<Rec>::None,
                    &action,
                    "0",
                    (&input.reason, Some(op_id)),
                )?;
                tx.execute(
                    "UPDATE holdings SET updated_at=$2 WHERE id=$1",
                    params![id, Utc::now().to_rfc3339()],
                )?;
                Ok(true)
            },
        )
    }
    pub fn check_or_register_corporate_actions(
        &self,
        snap: &Snap,
        id: &str,
        quote: &Quote,
    ) -> R<bool> {
        reject!(
            snap.option_contracts.contains_key(id),
            "期权不能套用股票行情或拆股调整"
        );
        let h = snap
            .holdings
            .iter()
            .find(|h| h.id == id)
            .ok_or_else(|| AppError::Validation("持仓不存在".into()))?;
        super::validation::validate_holding_valuation_evidence(
            h.quantity.filter(|q| *q > 0.0).unwrap_or(1.0),
            quote,
        )?;
        let from = snap
            .holding_trades
            .iter()
            .filter(|t| t.holding_id == id)
            .map(|t| t.occurred_on.as_str())
            .min()
            .unwrap_or(&h.valuation_date);
        let today = crate::models::market::today();
        for s in quote
            .splits
            .iter()
            .filter(|s| s.effective_on.as_str() > from && s.effective_on <= today)
        {
            if !has_split(&snap.corporate_actions, &h.id, s)? {
                return self.register_corporate_actions(id, quote);
            }
        }
        check_dismissed_and_pending(&snap.corporate_actions, &h.id, quote)
    }
    pub fn register_corporate_actions(&self, id: &str, quote: &Quote) -> R<bool> {
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        reject!(
            super::options::get(&tx, id)?.is_some(),
            "期权不能套用股票行情或拆股调整"
        );
        let (qty, val_date): (Option<f64>, String) = tx
            .query_row(
                "SELECT quantity, valuation_date FROM holdings WHERE id=$1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .ok_or_else(|| AppError::Validation("持仓不存在".into()))?;
        super::validation::validate_holding_valuation_evidence(
            qty.filter(|q| *q > 0.0).unwrap_or(1.0),
            quote,
        )?;
        let first = tx.query_json_vec::<pm::HoldingTrade>(
            "SELECT payload FROM holding_trades WHERE holding_id=$1 AND holding_id NOT IN (SELECT holding_id FROM trading_quarantine)", [id],
        )?.into_iter().map(|t| t.occurred_on).min();
        let (from, today, mut actions) = (
            first.as_deref().unwrap_or(&val_date),
            crate::models::market::today(),
            load_for_holding(&tx, id)?,
        );
        for s in quote
            .splits
            .iter()
            .filter(|s| s.effective_on.as_str() > from && s.effective_on <= today)
        {
            if has_split(&actions, id, s)? {
                continue;
            }
            let aid = format!(
                "{:x}",
                Sha256::digest(format!(
                    "{id}:{}:{}:{}:{}",
                    quote.symbol, s.effective_on, s.numerator, s.denominator
                ))
            );
            let action = Rec {
                id: aid.clone(),
                holding_id: id.into(),
                split: s.clone(),
                applied: false,
                dismissed: false,
                user_declared: false,
                symbol: quote.symbol.clone(),
                source_url: quote.source_url.clone(),
            };
            if tx.execute("INSERT INTO corporate_actions(id,holding_id,payload) VALUES ($1,$2,$3) ON CONFLICT(id) DO NOTHING", params![aid, id, serde_json::to_string(&action)?])? > 0 {
                super::financial::journal(&tx, id, "corporate.detected", &Option::<Rec>::None, &action, "0", ("行情发现公司行动，等待核对", None))?;
                tx.execute("UPDATE holdings SET updated_at=$2 WHERE id=$1", params![id, Utc::now().to_rfc3339()])?;
                actions.push(action);
            }
        }
        let pending = check_dismissed_and_pending(&actions, id, quote)?;
        tx.commit()?;
        Ok(pending)
    }
    #[cfg(test)]
    pub fn confirm_corporate_action(
        &self,
        id: &str,
        input: &pm::ConfirmCorporateActionInput,
    ) -> R<Snap> {
        self.review_corporate_action(id, input, "confirm")
    }
    pub fn review_corporate_action(
        &self,
        id: &str,
        input: &pm::ConfirmCorporateActionInput,
        mode: &str,
    ) -> R<Snap> {
        reject!(
            !["confirm", "reject", "revert"].contains(&mode),
            "公司行动操作无效"
        );
        let kind = if mode == "confirm" {
            "corporate".into()
        } else {
            format!("corporate.{mode}")
        };
        super::financial::run_op(self, &kind, id, input, |tx, before, op_id| {
            let mut action = load(tx)?
                .into_iter()
                .find(|a| a.id == id)
                .ok_or_else(|| AppError::NotFound("公司行动不存在".into()))?;
            reject!(
                (mode == "revert") != action.applied || action.dismissed,
                Conflict,
                "公司行动状态已变化，请重新核对"
            );
            let original = action.clone();
            reject!(
                input.reason.trim().is_empty() || input.reason.len() > 2000,
                "请填写核对依据"
            );
            reject!(
                before.holding_revisions.get(&action.holding_id) != Some(&input.expected_revision),
                Conflict,
                "持仓已更新，请重新核对"
            );
            reject!(
                before.cleared_trade_holdings.contains(&action.holding_id),
                "请先修复隔离交易链"
            );
            reject!(
                mode == "confirm"
                    && load(tx)?.iter().any(|a| a.holding_id == action.holding_id
                        && a.applied
                        && a.split.effective_on == action.split.effective_on),
                Conflict,
                "同日公司行动存在不同版本，请核对来源后修复"
            );
            (action.applied, action.dismissed) = (mode == "confirm", mode != "confirm");
            tx.execute(
                "UPDATE corporate_actions SET payload=$2 WHERE id=$1",
                params![id, serde_json::to_string(&action)?],
            )?;
            let mut h = before
                .holdings
                .iter()
                .find(|h| h.id == action.holding_id)
                .unwrap()
                .clone();
            if mode != "reject" {
                let adj = if mode == "revert" {
                    SplitEvent {
                        numerator: action.split.denominator.clone(),
                        denominator: action.split.numerator.clone(),
                        effective_on: action.split.effective_on.clone(),
                    }
                } else {
                    action.split.clone()
                };
                let factor = super::trades::split_ratio(&adj)?;
                h.current_price = h.current_price.map(|p| p / factor.to_f64().unwrap());
                super::amounts::split_reference(tx, &h.id, &adj)?;
                let trades: Vec<_> = before
                    .holding_trades
                    .iter()
                    .filter(|t| t.holding_id == h.id)
                    .cloned()
                    .collect();
                reject!(
                    trades.is_empty(),
                    "手工持仓请直接按实际数量核对；公司行动确认需要真实成交链"
                );
                let summary = position(tx, &h.id, &trades)?;
                super::trades::rebuild(tx, &h, &summary)?;
                tx.execute("UPDATE holdings SET valuation_date='' WHERE id=$1", [&h.id])?;
            }
            super::financial::journal(
                tx,
                &h.id,
                &format!("corporate.{mode}"),
                &original,
                &action,
                "0",
                (&input.reason, Some(op_id)),
            )?;
            tx.execute(
                "UPDATE holdings SET updated_at=$2 WHERE id=$1",
                params![h.id, Utc::now().to_rfc3339()],
            )?;
            Ok(true)
        })
    }
}
