//! Durable financial operation receipts and append-only evidence.
use crate::storage::{params, Connection, OptionalRow, Transaction};
use crate::{db::Database, models::portfolio as pm, AppError, AppResult as R};
use chrono::Utc;
use serde::Serialize;
use sha2::{Digest, Sha256};
use uuid::Uuid;
type Snap = pm::Snapshot;
pub(super) fn initialize(conn: &Connection) -> R<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS financial_operations ( id TEXT PRIMARY KEY, request_hash TEXT NOT NULL, payload TEXT NOT NULL, created_at TEXT NOT NULL ); CREATE TABLE IF NOT EXISTS financial_journal ( id TEXT PRIMARY KEY, holding_id TEXT NOT NULL, kind TEXT NOT NULL, before_payload TEXT NOT NULL, after_payload TEXT NOT NULL, cash_delta TEXT NOT NULL, reason TEXT NOT NULL, created_at TEXT NOT NULL, operation_id TEXT NOT NULL ); CREATE INDEX IF NOT EXISTS financial_journal_holding ON financial_journal(holding_id,created_at); CREATE TABLE IF NOT EXISTS trading_quarantine ( holding_id TEXT PRIMARY KEY, payload TEXT NOT NULL, reason TEXT NOT NULL, created_at TEXT NOT NULL ); CREATE TABLE IF NOT EXISTS cash_state ( holding_id TEXT PRIMARY KEY, currency TEXT NOT NULL, amount TEXT NOT NULL, baseline_id TEXT NOT NULL, confirmed_on TEXT NOT NULL, confirmed_at TEXT NOT NULL, needs_reconciliation INTEGER NOT NULL DEFAULT 0 ); CREATE TABLE IF NOT EXISTS corporate_actions ( id TEXT PRIMARY KEY, holding_id TEXT NOT NULL, payload TEXT NOT NULL ); CREATE TABLE IF NOT EXISTS holding_amounts ( holding_id TEXT PRIMARY KEY REFERENCES holdings(id) ON DELETE CASCADE DEFERRABLE INITIALLY IMMEDIATE, payload TEXT NOT NULL );",
    )?;
    Ok(())
}
pub(super) fn operation<T: Serialize>(kind: &str, id: &str, input: &T) -> R<(String, String)> {
    let hash = format!("{:x}", Sha256::digest(serde_json::to_vec(input)?));
    let key = if matches!(
        kind,
        "create" | "amount" | "corporate.declare" | "option.price"
    ) {
        format!("{kind}:{id}")
    } else {
        format!("{kind}:{id}:{hash}")
    };
    Ok((key, hash))
}
pub(super) fn replay(conn: &Connection, op: &(String, String)) -> R<Option<Snap>> {
    conn.query_opt(
        "SELECT request_hash FROM financial_operations WHERE id=$1",
        [&op.0],
        |r| r.get::<_, String>(0),
    )?
    .map(|hash| {
        reject!(
            hash != op.1,
            Conflict,
            "请求编号已用于不同内容，请核对原操作"
        );
        Database::snapshot_on(conn)
    })
    .transpose()
}
pub(super) fn complete(conn: &Connection, op: &(String, String)) -> R<Snap> {
    let snap = Database::snapshot_on(conn)?;
    let payload = serde_json::to_string(&serde_json::json!({"committed":true,"operationId":op.0}))?;
    conn.execute(
        "INSERT INTO financial_operations(id,request_hash,payload,created_at) VALUES ($1,$2,$3,$4)",
        params![op.0, op.1, payload, Utc::now().to_rfc3339()],
    )?;
    Ok(snap)
}
pub(super) fn run_op_with<F>(db: &Database, op: (String, String), body: F) -> R<Snap>
where
    F: FnOnce(&Transaction<'_>, &Snap, &str) -> R<bool>,
{
    let mut conn = db.conn()?;
    let tx = conn.transaction()?;
    if let Some(s) = replay(&tx, &op)? {
        return Ok(s);
    }
    let before = super::daily::prepare(&tx)?;
    if body(&tx, &before, &op.0)? {
        super::daily::finish(&tx, &before, None)?;
    }
    let snap = complete(&tx, &op)?;
    tx.commit()?;
    Ok(snap)
}
pub(super) fn run_op<T: Serialize, F>(db: &Database, k: &str, id: &str, i: &T, body: F) -> R<Snap>
where
    F: FnOnce(&Transaction<'_>, &Snap, &str) -> R<bool>,
{
    run_op_with(db, operation(k, id, i)?, body)
}
pub(super) fn journal<T: Serialize, U: Serialize>(
    conn: &Connection,
    hid: &str,
    kind: &str,
    before: &T,
    after: &U,
    cash_delta: &str,
    meta: (&str, Option<&str>),
) -> R<()> {
    let id = Uuid::new_v4().to_string();
    conn.execute(
        "INSERT INTO financial_journal(id,holding_id,kind,before_payload,after_payload,cash_delta,reason,created_at,operation_id) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)",
        params![id, hid, kind, serde_json::to_string(before)?, serde_json::to_string(after)?, cash_delta, meta.0, Utc::now().to_rfc3339(), meta.1.unwrap_or(&id)],
    )?;
    Ok(())
}
impl Database {
    pub fn preview_trade_repair(
        &self,
        id: &str,
        i: &pm::TradeRepairInput,
    ) -> R<pm::HoldingTradeSummary> {
        validate_repair(&*self.conn()?, id, i)
    }
    pub fn repair_trades(&self, id: &str, input: &pm::TradeRepairInput) -> R<Snap> {
        run_op(self, "repair", id, input, |tx, before, op_id| {
            let summary = validate_repair(tx, id, input)?;
            let raw: String = tx.query_row(
                "SELECT payload FROM trading_quarantine WHERE holding_id=$1",
                [id],
                |r| r.get(0),
            )?;
            journal(
                tx,
                id,
                "trade.repair",
                &raw,
                &input.trades,
                "0",
                (&input.reason, Some(op_id)),
            )?;
            tx.execute("DELETE FROM holding_trades WHERE holding_id=$1", [id])?;
            for t in &input.trades {
                tx.execute(
                    "INSERT INTO holding_trades(id,holding_id,payload,created_at) VALUES ($1,$2,$3,$4)",
                    params![t.id, id, serde_json::to_string(t)?, t.created_at],
                )?;
            }
            tx.execute("DELETE FROM trading_quarantine WHERE holding_id=$1", [id])?;
            let h = before.holdings.iter().find(|h| h.id == id).unwrap();
            super::trades::rebuild(tx, h, &summary)?;
            Ok(true)
        })
    }
    /// Called under the authenticated account lock, before rejecting a stale global revision.
    pub fn replay_financial_request(
        &self,
        method: &str,
        path: &str,
        v: &serde_json::Value,
    ) -> R<Option<Snap>> {
        fn de<T: serde::de::DeserializeOwned>(v: &serde_json::Value) -> R<T> {
            Ok(serde_json::from_value(v.clone())?)
        }
        let Some(p) = path.strip_prefix("/api/") else {
            return Ok(None);
        };
        let seg = |pre, suf| p.strip_prefix(pre).and_then(|s| s.strip_suffix(suf));
        let op = match (method, p) {
            ("POST", "holding-trades") => {
                let i: pm::HoldingTradeInput = de(v)?;
                operation("create", &i.request_id, &i)?
            }
            ("PUT", p) if p.starts_with("holding-trades/") => {
                operation("edit", &p[15..], &de::<pm::HoldingTradeUpdateInput>(v)?)?
            }
            ("DELETE", p) if p.starts_with("holding-trades/") => {
                operation("delete", &p[15..], &de::<pm::HoldingTradeDeleteInput>(v)?)?
            }
            ("PUT", _) if seg("holdings/", "/option-price").is_some() => {
                let i: crate::models::options::OptionPriceInput = de(v)?;
                operation(
                    "option.price",
                    &i.request_id,
                    &(seg("holdings/", "/option-price").unwrap(), &i),
                )?
            }
            ("PUT", _) if seg("holdings/", "/amount").is_some() => {
                let i: crate::models::daily::AmountInput = de(v)?;
                operation("amount", &i.request_id, &(p, &i))?
            }
            ("DELETE", p) if p.starts_with("holdings/") && !p[9..].contains('/') => {
                operation("holding.delete", &p[9..], &de::<pm::HoldingDeleteInput>(v)?)?
            }
            ("POST", _) if seg("holdings/", "/trade-repair").is_some() => operation(
                "repair",
                seg("holdings/", "/trade-repair").unwrap(),
                &de::<pm::TradeRepairInput>(v)?,
            )?,
            ("POST", _) if seg("holdings/", "/corporate-actions").is_some() => {
                let i: pm::ManualCorporateActionInput = de(v)?;
                operation(
                    "corporate.declare",
                    &i.request_id,
                    &(seg("holdings/", "/corporate-actions").unwrap(), &i),
                )?
            }
            ("POST", p) if p.starts_with("corporate-actions/") => {
                let Some((id, m)) = p[18..]
                    .rsplit_once('/')
                    .filter(|(_, m)| ["confirm", "reject", "revert"].contains(m))
                else {
                    return Ok(None);
                };
                let k = if m == "confirm" {
                    "corporate".into()
                } else {
                    format!("corporate.{m}")
                };
                operation(&k, id, &de::<pm::ConfirmCorporateActionInput>(v)?)?
            }
            _ => return Ok(None),
        };
        replay(&*self.conn()?, &op)
    }
    pub fn financial_history(&self, holding_id: &str) -> R<serde_json::Value> {
        let conn = self.conn()?;
        let records = conn.query_all(
            "SELECT id,kind,before_payload,after_payload,cash_delta,reason,created_at,operation_id FROM financial_journal WHERE holding_id=$1 ORDER BY created_at,id",
            [holding_id],
            |r| Ok(serde_json::json!({"id":r.get::<_,String>(0)?,"kind":r.get::<_,String>(1)?,"before":r.get::<_,String>(2)?,"after":r.get::<_,String>(3)?,"cashDelta":r.get::<_,String>(4)?,"reason":r.get::<_,String>(5)?,"createdAt":r.get::<_,String>(6)?,"operationId":r.get::<_,String>(7)?})),
        )?;
        let quarantine = conn
            .query_row("SELECT payload,reason,created_at FROM trading_quarantine WHERE holding_id=$1", [holding_id], |r| {
                Ok(serde_json::json!({"payload":r.get::<_,String>(0)?,"reason":r.get::<_,String>(1)?,"createdAt":r.get::<_,String>(2)?}))
            })
            .optional()?;
        Ok(serde_json::json!({"records":records,"quarantine":quarantine}))
    }
}
fn validate_repair(
    conn: &Connection,
    id: &str,
    input: &pm::TradeRepairInput,
) -> R<pm::HoldingTradeSummary> {
    let s = Database::snapshot_on(conn)?;
    reject!(
        !s.cleared_trade_holdings.iter().any(|h| h == id),
        "该持仓没有隔离记录"
    );
    reject!(
        s.holding_revisions.get(id) != Some(&input.expected_revision),
        Conflict,
        "持仓已更新，请重新预览修复"
    );
    reject!(
        input.reason.trim().is_empty()
            || input.reason.chars().count() > 2000
            || input.trades.is_empty(),
        "修复需保留至少一笔有效交易并填写原因"
    );
    let h = s
        .holdings
        .iter()
        .find(|h| h.id == id)
        .ok_or_else(|| AppError::Validation("找不到对应持仓".into()))?;
    reject!(
        input
            .trades
            .iter()
            .any(|t| t.holding_id != id || t.currency != h.currency),
        "修复交易必须属于当前持仓与币种"
    );
    for t in &input.trades {
        reject!(
            s.holding_trades.iter().any(|o| o.id == t.id
                || (!t.external_id.is_empty()
                    && o.account == t.account
                    && o.external_id == t.external_id)),
            Conflict,
            "修复记录与其他持仓交易编号冲突"
        );
    }
    super::corporate::position(conn, id, &input.trades)
}
