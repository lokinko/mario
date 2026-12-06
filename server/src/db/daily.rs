//! Daily observations are authoritative; filled daily totals are a disposable cache.
//! All helpers taking a connection also accept a transaction and never re-lock Database.
use crate::db::validation::{validate_currency, validate_non_negative};
use crate::db::Database;
use crate::models::daily as dm;
use crate::models::portfolio::{FinancialProfile, Holding, Snapshot};
use crate::storage::{params, Connection};
use crate::{valuation, AppError, AppResult};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use rust_decimal::{prelude::ToPrimitive, Decimal};
use std::collections::{BTreeMap, BTreeSet};
dto! {
    #[derive(Default)] #[serde(deny_unknown_fields)] struct Entry { #[serde(default)] option: Option<crate::models::options::OptionContract>, #[serde(default)] accounting: Option<crate::models::accounting::AccountingHolding>, #[serde(default)] exact_liabilities: Option<String>, holding: Option<Holding>, removed: bool, confirmed_on: Option<String>, base_currency: Option<String>, liabilities: Option<f64>, actual_update: bool, #[serde(default)] request_id: Option<String> }
}
fn parse_day(value: &str) -> AppResult<NaiveDate> {
    let date = NaiveDate::parse_from_str(value, "%Y-%m-%d")
        .map_err(|_| AppError::Validation("日期必须为 YYYY-MM-DD".into()))?;
    reject!(date.to_string() != value, "日期格式无效");
    Ok(date)
}
fn stored_tz(conn: &Connection) -> AppResult<Option<String>> {
    Ok(conn.query_opt(
        "SELECT timezone FROM daily_settings WHERE id='account'",
        [],
        |r| r.get(0),
    )?)
}
fn timezone(conn: &Connection) -> AppResult<String> {
    Ok(stored_tz(conn)?
        .unwrap_or_else(|| iana_time_zone::get_timezone().unwrap_or_else(|_| "UTC".into())))
}
fn day_in_tz(tz: &str, now: DateTime<Utc>) -> AppResult<String> {
    let tz: chrono_tz::Tz = tz
        .parse()
        .map_err(|_| AppError::Validation("记账时区无效".into()))?;
    Ok(now.with_timezone(&tz).date_naive().to_string())
}
fn today_at(conn: &Connection, now: DateTime<Utc>) -> AppResult<String> {
    day_in_tz(&timezone(conn)?, now)
}
fn put(conn: &Connection, day: &str, entity: &str, entry: &Entry) -> AppResult<()> {
    conn.execute("INSERT INTO daily_entries(id,day,entity_id,payload) VALUES ($1,$2,$3,$4) ON CONFLICT(id) DO UPDATE SET payload=excluded.payload", params![format!("{day}:{entity}"), day, entity, serde_json::to_string(entry)?])?;
    Ok(())
}
fn put_base(conn: &Connection, day: &str, base: &str, actual: bool) -> AppResult<()> {
    put(
        conn,
        day,
        "$base",
        &Entry {
            base_currency: Some(base.into()),
            actual_update: actual,
            ..Default::default()
        },
    )
}
fn put_liabilities(
    conn: &Connection,
    day: &str,
    p: &FinancialProfile,
    actual: bool,
) -> AppResult<()> {
    put(
        conn,
        day,
        "$liabilities",
        &Entry {
            liabilities: Some(p.liabilities),
            exact_liabilities: p.exact_amounts.as_ref().map(|a| a.liabilities.clone()),
            actual_update: actual,
            ..Default::default()
        },
    )
}
fn latest_entry(conn: &Connection, day: &str, entity: &str) -> AppResult<Option<Entry>> {
    conn.query_json_opt("SELECT payload FROM daily_entries WHERE entity_id=$1 AND day<=$2 ORDER BY day DESC LIMIT 1", params![entity, day])
}
fn asset_entry(h: &Holding, actual: bool, confirmed: Option<String>, s: &Snapshot) -> Entry {
    Entry {
        option: s.option_contracts.get(&h.id).cloned(),
        accounting: s
            .accounting
            .as_ref()
            .and_then(|a| a.holdings.get(&h.id))
            .cloned(),
        holding: Some(h.clone()),
        confirmed_on: confirmed,
        actual_update: actual,
        ..Entry::default()
    }
}
fn valuation_day(h: &Holding) -> Option<String> {
    (!h.valuation_date.is_empty()).then(|| h.valuation_date.clone())
}
fn dec_opt(exact: Option<&str>, fallback: Option<f64>) -> Option<Decimal> {
    exact
        .map(str::to_owned)
        .or_else(|| fallback.map(|v| v.to_string()))
        .and_then(|v| Decimal::from_str_exact(&v).ok())
}
fn pct_change(at: Option<f64>, bt: Option<f64>, av: Option<f64>, bv: Option<f64>) -> Option<f64> {
    let (a, b) = at.zip(bt).filter(|(a, b)| *a > 0.0 && *b > 0.0)?;
    av.zip(bv).map(|(av, bv)| (bv / b - av / a) * 100.0)
}
fn delta(a: &dm::DailyRecord, b: &dm::DailyRecord) -> Option<f64> {
    (a.base_currency == b.base_currency).then(|| {
        (dec_opt(b.exact_total_assets.as_deref(), b.total_assets)?
            - dec_opt(a.exact_total_assets.as_deref(), a.total_assets)?)
        .to_f64()
    })?
}
fn asset_delta(a: Option<&dm::DailyAsset>, b: Option<&dm::DailyAsset>) -> Option<f64> {
    let amt = |x: Option<&dm::DailyAsset>| {
        x.map_or(Some(Decimal::ZERO), |x| {
            dec_opt(x.exact_base_value.as_deref(), x.base_value)
        })
    };
    (amt(b)? - amt(a)?).to_f64()
}
fn initialize_at(conn: &Connection, snapshot: &Snapshot, day: &str) -> AppResult<()> {
    conn.execute(
        "INSERT INTO daily_settings(id,timezone) VALUES ('account',$1) ON CONFLICT DO NOTHING",
        [timezone(conn)?],
    )?;
    if conn.query_row("SELECT COUNT(*) FROM daily_entries", [], |r| {
        r.get::<_, i64>(0)
    })? == 0
    {
        put_base(conn, day, &snapshot.profile.base_currency, false)?;
        put_liabilities(conn, day, &snapshot.profile, false)?;
        for h in &snapshot.holdings {
            put(
                conn,
                day,
                &h.id,
                &asset_entry(h, false, valuation_day(h), snapshot),
            )?;
        }
    }
    Ok(())
}
pub(super) fn prepare(conn: &Connection) -> AppResult<Snapshot> {
    prepare_at(conn, Utc::now())
}
fn prepare_at(conn: &Connection, now: DateTime<Utc>) -> AppResult<Snapshot> {
    let (snapshot, day) = (Database::snapshot_on(conn)?, today_at(conn, now)?);
    initialize_at(conn, &snapshot, &day)?;
    if conn
        .query_row("SELECT MAX(day) FROM daily_totals", [], |r| {
            r.get::<_, Option<String>>(0)
        })?
        .as_deref()
        .is_none_or(|v| v < day.as_str())
    {
        rebuild_at(conn, &day)?;
    }
    Ok(snapshot)
}
pub(super) fn finish(
    conn: &Connection,
    before: &Snapshot,
    confirmation: Option<&str>,
) -> AppResult<()> {
    finish_at(conn, before, confirmation, Utc::now())
}
fn finish_at(
    conn: &Connection,
    before: &Snapshot,
    confirmation: Option<&str>,
    now: DateTime<Utc>,
) -> AppResult<()> {
    let (after, day) = (Database::snapshot_on(conn)?, today_at(conn, now)?);
    for h in &after.holdings {
        let old = before.holdings.iter().find(|o| o.id == h.id);
        let acc = |s: &Snapshot| {
            serde_json::to_value(s.accounting.as_ref().and_then(|a| a.holdings.get(&h.id)))
        };
        if old.map(serde_json::to_value).transpose()? != Some(serde_json::to_value(h)?)
            || acc(before)? != acc(&after)?
            || confirmation == Some(h.id.as_str())
        {
            let confirmed = if confirmation == Some(h.id.as_str()) {
                Some(day.clone())
            } else if old.is_none_or(|o| {
                o.market_value != h.market_value
                    || o.valuation_date != h.valuation_date
                    || o.currency != h.currency
            }) {
                valuation_day(h)
            } else {
                latest_entry(conn, &day, &h.id)?.and_then(|e| e.confirmed_on)
            };
            put(conn, &day, &h.id, &asset_entry(h, true, confirmed, &after))?;
        }
    }
    for h in before
        .holdings
        .iter()
        .filter(|h| !after.holdings.iter().any(|a| a.id == h.id))
    {
        let mut e = latest_entry(conn, &day, &h.id)?
            .unwrap_or_else(|| asset_entry(h, false, valuation_day(h), before));
        (e.removed, e.actual_update, e.request_id) = (true, true, None);
        put(conn, &day, &h.id, &e)?;
    }
    if before.profile.base_currency != after.profile.base_currency {
        put_base(conn, &day, &after.profile.base_currency, true)?;
    }
    fn liab(s: &Snapshot) -> Option<&String> {
        s.profile.exact_amounts.as_ref().map(|a| &a.liabilities)
    }
    if before.profile.liabilities != after.profile.liabilities || liab(before) != liab(&after) {
        put_liabilities(conn, &day, &after.profile, true)?;
    }
    rebuild_at(conn, &day)
}
fn rebuild_at(conn: &Connection, through: &str) -> AppResult<()> {
    let rows = conn.query_rows::<(String, String, String)>(
        "SELECT day,entity_id,payload FROM daily_entries ORDER BY day,entity_id",
        [],
    )?;
    conn.execute("DELETE FROM daily_totals", [])?;
    let Some(first) = rows.first() else {
        return Ok(());
    };
    let (mut day, end) = (
        parse_day(&first.0)?,
        parse_day(through)?.max(parse_day(&rows.last().unwrap().0)?),
    );
    reject!((end - day).num_days() > 36600, "每日历史跨度超过 100 年");
    let (mut state, mut idx, mut previous) = (
        BTreeMap::<String, (String, Entry)>::new(),
        0,
        None::<dm::DailyRecord>,
    );
    while day <= end {
        let (key, mut actual) = (day.to_string(), false);
        while idx < rows.len() && rows[idx].0 == key {
            let entry: Entry = serde_json::from_str(&rows[idx].2)?;
            actual |= entry.actual_update;
            state.insert(rows[idx].1.clone(), (key.clone(), entry));
            idx += 1;
        }
        let base = state
            .get("$base")
            .and_then(|(_, e)| e.base_currency.clone())
            .ok_or_else(|| AppError::Validation("每日历史缺少基准币种".into()))?;
        let liabilities = state
            .get("$liabilities")
            .and_then(|(_, e)| e.liabilities)
            .ok_or_else(|| AppError::Validation("每日历史缺少负债状态".into()))?;
        let mut assets = Vec::new();
        for (recorded, e) in state.values() {
            let Some(holding) = e.holding.clone().filter(|_| !e.removed || recorded == &key) else {
                continue;
            };
            let exact_base = if e.removed {
                Some(Decimal::ZERO)
            } else if let Some(exact) = &e.accounting {
                if !exact.usable {
                    None
                } else {
                    let amt = Decimal::from_str_exact(&exact.amounts.market_value)
                        .map_err(|_| AppError::Validation("每日资产原值无效".into()))?;
                    let rate = if holding.currency == base {
                        Some(Decimal::ONE)
                    } else if exact.base_currency == base {
                        exact
                            .fx_rate
                            .as_deref()
                            .map(Decimal::from_str_exact)
                            .transpose()
                            .map_err(|_| AppError::Validation("每日资产汇率无效".into()))?
                    } else {
                        None
                    };
                    rate.and_then(|r| amt.checked_mul(r))
                }
            } else {
                valuation::normalize_holding(&holding, &base)
                    .and_then(|h| Decimal::from_str_exact(&h.market_value.to_string()).ok())
            };
            assets.push(dm::DailyAsset {
                exact_base_value: exact_base.map(|v| v.normalize().to_string()),
                accounting: e.accounting.clone(),
                holding,
                confirmed_on: e.confirmed_on.clone(),
                carried: e.confirmed_on.as_deref() != Some(key.as_str()),
                removed: e.removed,
                base_value: exact_base.and_then(|v| v.to_f64()),
                previous_day_change: None,
                pct_point_change: None,
                change_kind: "baseline".into(),
            });
        }
        let missing_fx: Vec<String> = assets
            .iter()
            .filter(|a| a.base_value.is_none())
            .map(|a| a.holding.name.clone())
            .collect();
        let exact_total = missing_fx
            .is_empty()
            .then(|| {
                assets.iter().try_fold(Decimal::ZERO, |sum, a| {
                    sum.checked_add(
                        Decimal::from_str_exact(a.exact_base_value.as_deref().unwrap())
                            .map_err(|_| AppError::Validation("每日合计原值无效".into()))?,
                    )
                    .ok_or_else(|| AppError::Validation("每日合计溢出".into()))
                })
            })
            .transpose()?;
        let exact_liabilities = state
            .get("$liabilities")
            .and_then(|(_, e)| e.exact_liabilities.clone())
            .unwrap_or_else(|| liabilities.to_string());
        let liability = Decimal::from_str_exact(&exact_liabilities)
            .map_err(|_| AppError::Validation("每日负债无效".into()))?;
        let mut record = dm::DailyRecord {
            exact_total_assets: exact_total.map(|v| v.normalize().to_string()),
            exact_liabilities,
            exact_net_assets: exact_total.map(|v| (v - liability).normalize().to_string()),
            day: key.clone(),
            base_currency: base,
            total_assets: exact_total.and_then(|v| v.to_f64()),
            liabilities,
            net_assets: exact_total.and_then(|v| (v - liability).to_f64()),
            carried: !actual,
            assets,
            missing_fx,
            previous_day_change: None,
        };
        if let Some(prev) = &previous {
            record.previous_day_change = delta(prev, &record);
            for a in &mut record.assets {
                let prior = prev
                    .assets
                    .iter()
                    .find(|p| p.holding.id == a.holding.id && !p.removed);
                a.change_kind = if a.removed {
                    "removed"
                } else if prior.is_none() {
                    "added"
                } else {
                    "existing"
                }
                .into();
                if prev.base_currency == record.base_currency {
                    a.previous_day_change = asset_delta(prior, Some(a));
                    a.pct_point_change = pct_change(
                        prev.total_assets,
                        record.total_assets,
                        prior.map_or(Some(0.0), |p| p.base_value),
                        a.base_value,
                    );
                }
            }
        }
        conn.execute(
            "INSERT INTO daily_totals(day,payload) VALUES ($1,$2)",
            params![key, serde_json::to_string(&record)?],
        )?;
        previous = Some(record);
        day += Duration::days(1);
    }
    Ok(())
}
pub(super) fn rebuild(conn: &Connection) -> AppResult<()> {
    rebuild_at(conn, &today_at(conn, Utc::now())?)
}
impl Database {
    pub fn ensure_daily(&self, input: &dm::EnsureInput) -> AppResult<dm::DailyHistory> {
        day_in_tz(&input.timezone, Utc::now())?;
        let mut conn = self.conn()?;
        let ready = match stored_tz(&conn)? {
            Some(tz) => {
                let today = day_in_tz(&tz, Utc::now())?;
                conn.query_row("SELECT MAX(day) FROM daily_totals", [], |r| {
                    r.get::<_, Option<String>>(0)
                })?
                .as_deref()
                .is_some_and(|d| d >= today.as_str())
            }
            None => false,
        };
        if !ready {
            let tx = conn.transaction()?;
            tx.execute("INSERT INTO daily_settings(id,timezone) VALUES ('account',$1) ON CONFLICT DO NOTHING", [&input.timezone])?;
            prepare(&tx)?;
            tx.commit()?;
        }
        drop(conn);
        self.daily_history(&dm::HistoryQuery {
            limit: Some(30),
            ..Default::default()
        })
    }
    pub fn daily_history(&self, q: &dm::HistoryQuery) -> AppResult<dm::DailyHistory> {
        for d in [&q.from, &q.to, &q.before].into_iter().flatten() {
            parse_day(d)?;
        }
        reject!(
            q.from
                .as_ref()
                .zip(q.to.as_ref())
                .is_some_and(|(f, t)| f > t),
            "开始日期不能晚于结束日期"
        );
        let (limit, conn) = (q.limit.unwrap_or(30).clamp(1, 400), self.conn()?);
        let mut records: Vec<dm::DailyRecord> = conn.query_json_vec(
            "SELECT payload FROM daily_totals WHERE ($1::text IS NULL OR day>=$1) AND ($2::text IS NULL OR day<=$2) AND ($3::text IS NULL OR day<$3) ORDER BY day DESC LIMIT $4",
            params![q.from, q.to, q.before, limit + 1],
        )?;
        let next_before = (records.len() > limit).then(|| records[limit - 1].day.clone());
        records.truncate(limit);
        Ok(dm::DailyHistory {
            timezone: timezone(&conn)?,
            today: today_at(&conn, Utc::now())?,
            records,
            next_before,
        })
    }
    pub fn daily_compare(&self, q: &dm::CompareQuery) -> AppResult<dm::DailyComparison> {
        parse_day(&q.from)?;
        parse_day(&q.to)?;
        reject!(q.from > q.to, "开始日期不能晚于结束日期");
        let conn = self.conn()?;
        let read = |day: &str| -> AppResult<dm::DailyRecord> {
            conn.query_json_opt("SELECT payload FROM daily_totals WHERE day=$1", [day])?
                .ok_or_else(|| AppError::Validation("该日期尚无资产记录".into()))
        };
        Ok(compare(read(&q.from)?, read(&q.to)?))
    }
    pub fn update_holding_amount(&self, id: &str, input: &dm::AmountInput) -> AppResult<Snapshot> {
        let exact = crate::models::decimal::parse(&input.amount)?;
        let amount = exact
            .to_f64()
            .ok_or_else(|| AppError::Validation("金额超出范围".into()))?;
        validate_non_negative(&[amount])?;
        reject!(amount > 1e15, "金额超过允许范围");
        reject!(
            input.request_id.is_empty() || input.request_id.len() > 128,
            "保存请求编号无效"
        );
        let (mut conn, now) = (self.conn()?, Utc::now());
        let tx = conn.transaction()?;
        let op = super::financial::operation(
            "amount",
            &input.request_id,
            &(format!("holdings/{id}/amount"), input),
        )?;
        if let Some(s) = super::financial::replay(&tx, &op)? {
            return Ok(s);
        }
        let (before, day) = (prepare_at(&tx, now)?, today_at(&tx, now)?);
        reject!(
            before.option_contracts.contains_key(id),
            "请从期权合约报价入口更新权利金"
        );
        let holding = before
            .holdings
            .iter()
            .find(|h| h.id == id)
            .ok_or_else(|| AppError::Validation("找不到要更新的资产".into()))?;
        reject!(
            before.cleared_trade_holdings.iter().any(|x| x == id),
            "交易链已隔离，请先修复原始记录"
        );
        if latest_entry(&tx, &day, id)?
            .is_some_and(|e| e.request_id.as_deref() == Some(&input.request_id))
            && holding.market_value == amount
        {
            tx.commit()?;
            drop(conn);
            return self.snapshot();
        }
        reject!(
            before.holding_revisions.get(id) != Some(&input.expected_revision),
            Conflict,
            "该资产已更新，请核对最新金额后重试；输入已保留"
        );
        reject!(
            holding.quantity == Some(0.0) && amount > 0.0,
            "持仓数为 0，请先更新持仓数和当前价格"
        );
        let cur_price = holding.quantity.and_then(|q| {
            if q > 0.0 {
                Some(amount / q)
            } else {
                holding.current_price
            }
        });
        super::portfolio::validate_detail_totals(
            holding.cost_price,
            holding.quantity,
            cur_price,
            amount,
            holding.cost_basis,
        )?;
        tx.execute("UPDATE holdings SET market_value=$2, valuation_date=$3, updated_at=$4, current_price=CASE WHEN quantity > 0 THEN $2 / quantity WHEN quantity = 0 THEN current_price ELSE NULL END WHERE id=$1", params![id, amount, day, Utc::now().to_rfc3339()])?;
        tx.execute("DELETE FROM holding_valuations WHERE holding_id=$1", [id])?;
        super::amounts::set_market_value(&tx, holding, exact)?;
        if holding.asset_class == "现金" {
            super::cash::confirm(&tx, id, &holding.currency, exact, &day)?;
        }
        super::fx::apply_holdings(&tx)?;
        finish_at(&tx, &before, Some(id), now)?;
        let mut entry = latest_entry(&tx, &day, id)?.unwrap();
        entry.request_id = Some(input.request_id.clone());
        put(&tx, &day, id, &entry)?;
        let cash_delta = if holding.asset_class != "现金" {
            "0".to_owned()
        } else {
            let prev = before
                .cash_balances
                .iter()
                .find(|b| b.holding_id == id)
                .map_or_else(|| holding.market_value.to_string(), |b| b.amount.clone());
            (exact
                - Decimal::from_str_exact(&prev)
                    .map_err(|_| AppError::Validation("原金额无效".into()))?)
            .normalize()
            .to_string()
        };
        super::financial::journal(
            &tx,
            id,
            "balance.confirm",
            &serde_json::json!({"holding":holding,"accounting":before.accounting.as_ref().and_then(|a|a.holdings.get(id)),"cashBalance":before.cash_balances.iter().find(|b|b.holding_id==id)}),
            &input.amount,
            &cash_delta,
            ("手动核对当前金额", Some(&op.0)),
        )?;
        let snapshot = super::financial::complete(&tx, &op)?;
        tx.commit()?;
        Ok(snapshot)
    }
}
pub fn compare(from: dm::DailyRecord, to: dm::DailyRecord) -> dm::DailyComparison {
    let compat = from.base_currency == to.base_currency;
    fn active_map(r: &dm::DailyRecord) -> BTreeMap<String, &dm::DailyAsset> {
        r.assets
            .iter()
            .filter(|a| !a.removed)
            .map(|a| (a.holding.id.clone(), a))
            .collect()
    }
    let (left, right) = (active_map(&from), active_map(&to));
    let keys: BTreeSet<_> = left.keys().chain(right.keys()).cloned().collect();
    let mut assets: Vec<_> = keys
        .into_iter()
        .map(|id| {
            let (a, b) = (left.get(&id).copied(), right.get(&id).copied());
            dm::AssetChange {
                id,
                name: b.or(a).unwrap().holding.name.clone(),
                status: if a.is_none() {
                    "added"
                } else if b.is_none() {
                    "removed"
                } else {
                    "existing"
                }
                .into(),
                previous: a.cloned(),
                current: b.cloned(),
                amount_change: compat.then(|| asset_delta(a, b)).flatten(),
                pct_point_change: compat
                    .then(|| {
                        pct_change(
                            from.total_assets,
                            to.total_assets,
                            a.map_or(Some(0.0), |x| x.base_value),
                            b.map_or(Some(0.0), |x| x.base_value),
                        )
                    })
                    .flatten(),
            }
        })
        .collect();
    assets.sort_by(|a, b| {
        b.amount_change
            .unwrap_or(0.0)
            .abs()
            .total_cmp(&a.amount_change.unwrap_or(0.0).abs())
    });
    let allocation_changes = if compat && from.total_assets.is_some() && to.total_assets.is_some() {
        let hs = |m: &BTreeMap<String, &dm::DailyAsset>| {
            m.values().map(|a| a.holding.clone()).collect::<Vec<_>>()
        };
        valuation::allocation_changes(&hs(&left), &hs(&right), &to.base_currency)
    } else {
        vec![]
    };
    dm::DailyComparison {
        amount_change: delta(&from, &to),
        from,
        to,
        assets,
        allocation_changes,
    }
}
pub(super) fn only_initial_entries(conn: &Connection) -> AppResult<bool> {
    let base_default = FinancialProfile::default().base_currency;
    for (entity, payload) in
        conn.query_rows::<(String, String)>("SELECT entity_id,payload FROM daily_entries", [])?
    {
        let e: Entry = serde_json::from_str(&payload)?;
        let initial = match entity.as_str() {
            "$base" => {
                e.base_currency.as_deref() == Some(base_default.as_str()) && e.liabilities.is_none()
            }
            "$liabilities" => e.liabilities == Some(0.0) && e.base_currency.is_none(),
            _ => false,
        };
        if !initial
            || e.holding.is_some()
            || e.removed
            || e.actual_update
            || e.confirmed_on.is_some()
            || e.request_id.is_some()
        {
            return Ok(false);
        }
    }
    Ok(true)
}
pub(super) fn validate(conn: &Connection) -> AppResult<()> {
    let settings =
        conn.query_rows::<(String, String)>("SELECT id,timezone FROM daily_settings", [])?;
    reject!(settings.len() > 1, "每日记账设置重复");
    reject!(
        settings
            .iter()
            .any(|(id, tz)| id != "account" || tz.parse::<chrono_tz::Tz>().is_err()),
        "每日记账设置无效"
    );
    let (today, epoch) = (
        parse_day(&today_at(conn, Utc::now())?)?,
        parse_day("1970-01-01")?,
    );
    for (id, day, entity, payload) in conn.query_rows::<(String, String, String, String)>(
        "SELECT id,day,entity_id,payload FROM daily_entries",
        [],
    )? {
        let (date, e): (_, Entry) = (parse_day(&day)?, serde_json::from_str(&payload)?);
        reject!(
            settings.len() != 1 || id != format!("{day}:{entity}") || date > today || date < epoch,
            "每日资产标识或日期无效"
        );
        if let Some(c) = &e.confirmed_on {
            parse_day(c)?;
        }
        match entity.as_str() {
            "$base"
                if e.holding.is_none() && e.liabilities.is_none() && e.base_currency.is_some() =>
            {
                validate_currency(e.base_currency.as_deref().unwrap())?
            }
            "$liabilities"
                if e.holding.is_none() && e.base_currency.is_none() && e.liabilities.is_some() =>
            {
                validate_non_negative(&[e.liabilities.unwrap()])?
            }
            _ if e.base_currency.is_none()
                && e.liabilities.is_none()
                && e.holding
                    .as_ref()
                    .is_some_and(|h| h.id == entity && !entity.starts_with('$')) =>
            {
                let h = e.holding.unwrap();
                if let Some(c) = e.option {
                    c.validate()?;
                    let q = h
                        .quantity
                        .ok_or_else(|| AppError::Validation("历史期权缺少张数".into()))?;
                    let price = h
                        .current_price
                        .ok_or_else(|| AppError::Validation("历史期权缺少权利金".into()))?;
                    reject!(
                        h.asset_class != "期权"
                            || !q.is_finite()
                            || q < 0.0
                            || q.fract() != 0.0
                            || !price.is_finite()
                            || price < 0.0
                            || !h.cost_basis.is_finite()
                            || h.cost_basis.abs() > 1e15,
                        "历史期权数量或价格无效"
                    );
                    let exp = c
                        .value(
                            crate::models::decimal::parse(&q.to_string())?,
                            crate::models::decimal::parse(&price.to_string())?,
                        )?
                        .to_f64()
                        .unwrap();
                    reject!(
                        !h.market_value.is_finite()
                            || (h.market_value - exp).abs() > 0.005_f64.max(exp.abs() * 1e-10),
                        "历史期权市值不一致"
                    );
                } else {
                    reject!(h.asset_class == "期权", "历史期权缺少合约");
                    validate_non_negative(&[h.market_value, h.cost_basis])?;
                    super::portfolio::validate_detail_totals(
                        h.cost_price,
                        h.quantity,
                        h.current_price,
                        h.market_value,
                        h.cost_basis,
                    )?;
                }
                validate_currency(&h.currency)?;
                reject!(
                    h.fx_rate_to_base
                        .is_some_and(|v| !v.is_finite() || v <= 0.0 || v > 1e15),
                    "历史汇率无效"
                );
            }
            _ => return Err(AppError::Validation("每日资产内容无效".into())),
        }
    }
    rebuild(conn)
}
