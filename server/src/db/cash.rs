//! Per-account deposit balances tracked independently from securities executions.
use crate::storage::{params, Connection, OptionalRow};
use crate::{models::portfolio as pm, AppError, AppResult};
use chrono::Utc;
use rust_decimal::{prelude::ToPrimitive, Decimal};
use uuid::Uuid;
#[cfg(test)]
pub(crate) fn fund(db: &crate::db::Database, currency: &str) {
    let conn = db.conn().unwrap();
    if conn
        .query_row(
            "SELECT COUNT(*) FROM holdings WHERE asset_class='现金' AND currency=$1",
            [currency],
            |r| r.get::<_, i64>(0),
        )
        .unwrap()
        == 0
    {
        let id = Uuid::new_v4().to_string();
        conn.execute(
            "INSERT INTO holdings(id,symbol,name,asset_class,market_value,cost_basis,target_pct,currency,valuation_date,created_at,updated_at) VALUES ($1,'',$2,'现金',10000,0,0,$3,'2026-01-01','9999-01-01T00:00:00Z','2026-01-01T00:00:00Z')",
            params![id, format!("{currency} 存款"), currency],
        ).unwrap();
        initialize_balances(&conn).unwrap();
        conn.execute("UPDATE cash_state SET baseline_id='00000000-0000-0000-0000-000000000001' WHERE holding_id=$1", [&id]).unwrap();
    }
}
fn decimal(v: f64) -> AppResult<Decimal> {
    Decimal::from_str_exact(&v.to_string()).map_err(|_| AppError::Validation("存款余额无效".into()))
}
pub(super) fn states(conn: &Connection) -> AppResult<Vec<pm::CashBalanceState>> {
    Ok(conn.query_all(
        "SELECT currency,holding_id,amount,baseline_id,confirmed_on,confirmed_at,needs_reconciliation FROM cash_state ORDER BY currency, holding_id",
        [],
        |r| Ok(pm::CashBalanceState {
            currency: r.get(0)?, holding_id: r.get(1)?, amount: r.get(2)?, baseline_id: r.get(3)?,
            confirmed_on: r.get(4)?, confirmed_at: r.get(5)?, needs_reconciliation: r.get::<_, i64>(6)? != 0,
        }),
    )?)
}
pub(super) fn validate(conn: &Connection) -> AppResult<()> {
    for s in states(conn)? {
        let amt = crate::models::decimal::parse(&s.amount)?;
        let h = conn
            .query_row(
                "SELECT currency,asset_class,market_value FROM holdings WHERE id=$1",
                [&s.holding_id],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, f64>(2)?,
                    ))
                },
            )
            .optional()?;
        reject!(
            !h.is_some_and(|(c, cls, v)| c == s.currency
                && cls == "现金"
                && amt.to_f64() == Some(v)),
            "存款精确余额与资产投影不一致"
        );
        Uuid::parse_str(&s.baseline_id)
            .map_err(|_| AppError::Validation("存款核对基准编号无效".into()))?;
        chrono::NaiveDate::parse_from_str(&s.confirmed_on, "%Y-%m-%d")
            .map_err(|_| AppError::Validation("存款核对日期无效".into()))?;
        chrono::DateTime::parse_from_rfc3339(&s.confirmed_at)
            .map_err(|_| AppError::Validation("存款核对时间无效".into()))?;
    }
    Ok(())
}
/// Ensure every deposit account has an exact balance state without merging accounts.
pub(super) fn initialize_balances(conn: &Connection) -> AppResult<()> {
    let rows = conn.query_all(
        "SELECT id,currency,market_value,valuation_date FROM holdings WHERE asset_class='现金'",
        [],
        |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, f64>(2)?,
                r.get::<_, String>(3)?,
            ))
        },
    )?;
    for (id, currency, amount, day) in rows {
        let invalid = chrono::NaiveDate::parse_from_str(&day, "%Y-%m-%d").is_err();
        let day = if invalid { "1970-01-01" } else { &day };
        conn.execute(
            "INSERT INTO cash_state(currency,holding_id,amount,baseline_id,confirmed_on,confirmed_at,needs_reconciliation) VALUES ($1,$2,$3,$4,$5,$6,$7) ON CONFLICT(holding_id) DO NOTHING",
            params![currency, id, decimal(amount)?.normalize().to_string(), Uuid::new_v4().to_string(), day, Utc::now().to_rfc3339(), i64::from(invalid)],
        )?;
    }
    Ok(())
}
pub(super) fn confirm(
    conn: &Connection,
    id: &str,
    currency: &str,
    amount: Decimal,
    day: &str,
) -> AppResult<()> {
    conn.execute(
        "INSERT INTO cash_state(currency,holding_id,amount,baseline_id,confirmed_on,confirmed_at,needs_reconciliation) VALUES ($1,$2,$3,$4,$5,$6,0) ON CONFLICT(holding_id) DO UPDATE SET currency=excluded.currency,amount=excluded.amount,baseline_id=excluded.baseline_id,confirmed_on=excluded.confirmed_on,confirmed_at=excluded.confirmed_at,needs_reconciliation=0",
        params![currency, id, amount.normalize().to_string(), Uuid::new_v4().to_string(), day, Utc::now().to_rfc3339()],
    )?;
    Ok(())
}
pub(super) fn normalize_input(input: &mut pm::HoldingInput) -> AppResult<()> {
    if input.asset_class != "现金" {
        return Ok(());
    }
    if let Some(amount) = &input.cash_amount {
        input.market_value = crate::models::decimal::parse(amount)?
            .to_f64()
            .ok_or_else(|| AppError::Validation("金额超出范围".into()))?;
    }
    input.currency = input.currency.trim().to_ascii_uppercase();
    super::validation::validate_currency(&input.currency)?;
    input.name = input.name.trim().to_owned();
    reject!(
        input.name.is_empty() || input.name.chars().count() > 200,
        "请输入 200 字以内的存款账户名称"
    );
    input.symbol.clear();
    (
        input.cost_basis,
        input.target_pct,
        input.quantity,
        input.cost_price,
        input.current_price,
    ) = (0.0, 0.0, None, None, None);
    Ok(())
}
pub(super) fn guard(
    conn: &Connection,
    id: Option<&str>,
    input: &pm::HoldingInput,
) -> AppResult<()> {
    if let Some(id) = id {
        let old = conn
            .query_row("SELECT asset_class FROM holdings WHERE id=$1", [id], |r| {
                r.get::<_, String>(0)
            })
            .optional()?;
        reject!(
            old.is_some_and(|c| (c == "现金") != (input.asset_class == "现金")),
            "不能将存款与证券互相转换"
        );
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn multiple_deposit_accounts_round_trip_without_merging() {
        let account = crate::db::TestAccount::new();
        let db = account.open();
        fund(&db, "CNY");
        let dep: pm::HoldingInput = serde_json::from_value(serde_json::json!({
            "symbol": "ignored", "name": "工资卡", "assetClass": "现金", "marketValue": 0, "cashAmount": "123.45",
            "costBasis": 0, "targetPct": 0, "currency": "CNY", "valuationDate": "2026-01-01"
        })).unwrap();
        db.add_holding(&dep).unwrap();
        let exported = db.export_sync_data().unwrap();
        let s = db.snapshot().unwrap();
        assert_eq!(
            (s.holdings.len(), s.cash_balances.len(), s.total_value),
            (2, 2, 10123.45)
        );
        assert!(
            s.holdings.iter().any(|h| h.name == "CNY 存款")
                && s.holdings.iter().any(|h| h.name == "工资卡")
        );
        let copy = crate::db::Database::test();
        copy.import_sync_data(&exported).unwrap();
        let s2 = copy.snapshot().unwrap();
        assert_eq!(
            (s2.holdings.len(), s2.cash_balances.len(), s2.total_value),
            (2, 2, 10123.45)
        );
    }
}
