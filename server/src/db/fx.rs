use super::settings::user::UserSetting;
use crate::db::sync_format::{SyncDataset, SyncValue};
use crate::db::{daily, Database};
use crate::models::fx::{FxBook, FxOverrideInput, ManualRate};
use crate::models::portfolio::{Holding, HoldingInput};
use crate::storage::{params, Connection};
use crate::{AppError, AppResult};
use chrono::{NaiveDate, Utc};
use rust_decimal::{prelude::ToPrimitive, Decimal};
fn key(base: &str) -> String {
    UserSetting::FxBook(base).key()
}
pub(super) fn book_on(conn: &Connection, base: &str) -> AppResult<Option<FxBook>> {
    conn.query_json_opt("SELECT value FROM settings WHERE key=$1", [key(base)])
}
fn rate(book: &FxBook, currency: &str) -> (Option<f64>, String, String) {
    if currency.eq_ignore_ascii_case(&book.base_currency) {
        return (None, String::new(), String::new());
    }
    if let Some(m) = book.manual.get(currency) {
        return (Some(m.rate), "central_manual".into(), m.observed_on.clone());
    }
    if let Some(q) = book.quotes.iter().find(|q| q.from_currency == currency) {
        return (Some(q.rate), "central_daily".into(), q.observed_on.clone());
    }
    (None, String::new(), String::new())
}
pub(super) fn holding_input(
    conn: &Connection,
    input: &HoldingInput,
    base: &str,
) -> AppResult<HoldingInput> {
    let mut r = input.clone();
    if let Some(book) = book_on(conn, base)? {
        (r.fx_rate_to_base, r.fx_rate_source, r.fx_rate_observed_on) =
            rate(&book, &input.currency.trim().to_ascii_uppercase());
    }
    Ok(r)
}
pub(super) fn exact_rate_from_book(
    book: Option<&FxBook>,
    h: &Holding,
    base: &str,
) -> AppResult<Option<String>> {
    if h.currency.eq_ignore_ascii_case(base) {
        return Ok(Some("1".into()));
    }
    if let Some(book) = book.filter(|_| h.fx_rate_source.starts_with("central_")) {
        if let Some(m) = book.manual.get(&h.currency) {
            return Ok(Some(
                m.exact_rate.clone().unwrap_or_else(|| m.rate.to_string()),
            ));
        }
        if let Some(q) = book.quotes.iter().find(|q| q.from_currency == h.currency) {
            return Ok(Some(
                q.exact_rate.clone().unwrap_or_else(|| q.rate.to_string()),
            ));
        }
    }
    Ok(h.fx_rate_to_base.map(|v| v.to_string()))
}
pub(super) fn apply_holdings(conn: &Connection) -> AppResult<()> {
    let snap = Database::snapshot_on(conn)?;
    let Some(book) = book_on(conn, &snap.profile.base_currency)? else {
        return Ok(());
    };
    for h in snap.holdings {
        let (v, s, o) = rate(&book, &h.currency);
        if h.fx_rate_to_base != v || h.fx_rate_source != s || h.fx_rate_observed_on != o {
            conn.execute("UPDATE holdings SET fx_rate_to_base=$2,fx_rate_source=$3,fx_rate_observed_on=$4,updated_at=$5 WHERE id=$1", params![h.id, v, s, o, Utc::now().to_rfc3339()])?;
        }
    }
    Ok(())
}
impl Database {
    pub fn fx_book(&self, base: &str) -> AppResult<FxBook> {
        Ok(book_on(&*self.conn()?, base)?.unwrap_or_else(|| FxBook {
            base_currency: base.into(),
            ..Default::default()
        }))
    }
    pub fn save_fx_book(&self, book: &FxBook) -> AppResult<()> {
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        let before = tx
            .query_row("SELECT EXISTS(SELECT 1 FROM daily_settings)", [], |r| {
                r.get::<_, bool>(0)
            })?
            .then(|| daily::prepare(&tx))
            .transpose()?;
        tx.execute("INSERT INTO settings(key,value) VALUES ($1,$2) ON CONFLICT(key) DO UPDATE SET value=excluded.value", params![key(&book.base_currency), serde_json::to_string(book)?])?;
        apply_holdings(&tx)?;
        if let Some(before) = before {
            daily::finish(&tx, &before, None)?;
        }
        tx.commit()?;
        Ok(())
    }
    pub fn set_fx_override(&self, input: &FxOverrideInput) -> AppResult<FxBook> {
        let (base, currency) = (
            self.snapshot()?.profile.base_currency,
            input.currency.trim().to_ascii_uppercase(),
        );
        reject!(
            currency == base
                || !crate::models::market::SUPPORTED_CURRENCIES.contains(&currency.as_str()),
            "请选择需要换算的外币"
        );
        let mut book = self.fx_book(&base)?;
        let rate = if let Some(value) = &input.exact_rate {
            let exact = crate::models::decimal::parse(value)?;
            reject!(
                input.rate.is_none() || exact.is_zero() || exact > Decimal::from(1_000_000_000_i64),
                "汇率必须是有效正数，且不超过 10 亿；删除时不能附带精确汇率"
            );
            Some(
                exact
                    .to_f64()
                    .ok_or_else(|| AppError::Validation("汇率无效".into()))?,
            )
        } else {
            input.rate
        };
        if let Some(value) = rate {
            reject!(
                !value.is_finite() || value <= 0.0 || value > 1e9,
                "汇率必须是有效正数，且不超过 10 亿"
            );
            book.manual.insert(
                currency,
                ManualRate {
                    exact_rate: Some(
                        input
                            .exact_rate
                            .clone()
                            .unwrap_or_else(|| value.to_string()),
                    ),
                    rate: value,
                    observed_on: crate::models::market::today(),
                },
            );
        } else {
            book.manual.remove(&currency);
        }
        self.save_fx_book(&book)?;
        Ok(book)
    }
}
pub(super) fn validate_sync(dataset: &SyncDataset) -> AppResult<()> {
    let Some(table) = dataset.tables.iter().find(|t| t.name == "settings") else {
        return Ok(());
    };
    let bad = || AppError::Validation("统一汇率设置无效".into());
    let supported = |c: &str| crate::models::market::SUPPORTED_CURRENCIES.contains(&c);
    let valid_rate = |v: f64| v.is_finite() && v > 0.0 && v <= 1e9;
    let valid_exact = |exact: &Option<String>, view: f64| {
        exact.as_deref().is_none_or(|v| {
            Decimal::from_str_exact(v).ok().is_some_and(|n| {
                n > Decimal::ZERO
                    && n <= Decimal::from(1_000_000_000_i64)
                    && n.to_f64().is_some_and(|val| {
                        (val - view).abs() <= 4.0 * f64::EPSILON * val.abs().max(1.0)
                    })
            })
        })
    };
    let valid_day = |s: &str| {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok()
            && s <= crate::models::market::today().as_str()
    };
    let valid_quote = |q: &crate::models::market::quotes::FxRateQuote| {
        supported(&q.from_currency)
            && supported(&q.to_currency)
            && valid_rate(q.rate)
            && valid_exact(&q.exact_rate, q.rate)
            && valid_day(&q.requested_on)
            && valid_day(&q.observed_on)
            && q.observed_on <= q.requested_on
    };
    let mut seen = std::collections::HashSet::new();
    for row in &table.rows {
        let [SyncValue::Text(key), SyncValue::Text(value)] = row.as_slice() else {
            return Err(bad());
        };
        reject!(!seen.insert(key), "统一汇率设置无效");
        if let Some(base) = key.strip_prefix("fx.book.") {
            let b: FxBook = serde_json::from_str(value).map_err(|_| bad())?;
            reject!(
                !supported(base)
                    || b.base_currency != base
                    || b.checked_at < 0
                    || b.checked_at > Utc::now().timestamp() + 60
                    || (!b.requested_on.is_empty() && !valid_day(&b.requested_on))
                    || b.quotes.len() > 6
                    || b.manual.len() > 5
                    || b.error.len() > 16000
                    || b.quotes
                        .iter()
                        .any(|q| q.to_currency != base || !valid_quote(q))
                    || b.manual.iter().any(|(c, m)| !supported(c)
                        || c == base
                        || !valid_rate(m.rate)
                        || !valid_exact(&m.exact_rate, m.rate)
                        || !valid_day(&m.observed_on)),
                "统一汇率设置无效"
            );
        } else if key.starts_with("fx.quote.") {
            let q: crate::models::market::quotes::FxRateQuote =
                serde_json::from_str(value).map_err(|_| bad())?;
            reject!(
                !valid_quote(&q)
                    || key
                        != &format!(
                            "fx.quote.{}.{}.{}",
                            q.from_currency, q.to_currency, q.requested_on
                        ),
                "统一汇率设置无效"
            );
        }
    }
    Ok(())
}
