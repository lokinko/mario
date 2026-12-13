use crate::models::market::dividends::DividendHistory;
use crate::models::watch::{
    dividend_prices, grid::GridPlan, BandReference, Observation, WatchBoard,
};
use crate::models::watch::{WatchEntry, WatchInput, WatchRow, WatchStatus, MAX_WATCHES};
use crate::{db::Database, storage::params, AppError, AppResult};
mod rules;
use chrono::{Datelike, Duration, NaiveDate, Utc};
fn summary_payload(observation: &Observation) -> AppResult<String> {
    let mut summary = observation.clone();
    summary.trends = None;
    summary.dividend_history = None;
    Ok(serde_json::to_string(&summary)?)
}
/// One query for entry state, latest observation, prior valid close and unread status. The list
/// projection reads the persisted `summary_payload` directly without runtime JSONB stripping.
fn watch_rows(
    conn: &crate::storage::Connection,
    symbol: Option<&str>,
    rules: &crate::models::watch::rules::WatchRules,
) -> AppResult<Vec<WatchRow>> {
    let reference = |v| match v {
        BandReference::Lower => "lower",
        BandReference::Middle => "middle",
        BandReference::Upper => "upper",
    };
    // Probe the (symbol, day) index in reverse. A changed reference can make a
    // formerly non-positive band usable, so validate the selected tracks here.
    let values = conn.query_all(
        "SELECT e.payload,e.checked_at,e.checked_for,e.refresh_failed,
           CASE WHEN $1::text IS NULL THEN COALESCE(o.summary_payload, (o.payload::jsonb - 'trends' - 'dividendHistory')::text) ELSE o.payload END,
           EXISTS(SELECT 1 FROM watch_observations a WHERE a.symbol=e.symbol AND a.alert=1 AND a.read_at IS NULL),
           prev.summary
         FROM watch_entries e
         LEFT JOIN LATERAL (SELECT day,payload,summary_payload FROM watch_observations WHERE symbol=e.symbol ORDER BY day DESC LIMIT 1) o ON TRUE
         LEFT JOIN LATERAL (
           SELECT COALESCE(w.summary_payload,(f.j - 'trends' - 'dividendHistory')::text) AS summary
           FROM watch_observations w
           CROSS JOIN LATERAL (SELECT COALESCE(w.summary_payload,w.payload)::jsonb AS j) f
           WHERE w.symbol=e.symbol AND w.day<o.day
             AND f.j->>'yieldPct' IS NOT NULL AND f.j->>'dividendPerShare' IS NOT NULL
             AND (f.j->>'price')::numeric>0
             AND (f.j->'daily'->>($2::text))::numeric>0
             AND (f.j->'weekly'->>($3::text))::numeric>0
             AND ((f.j->'issues') - 'non_positive_band')='[]'::jsonb
             AND COALESCE(f.j->'dividendBasis'->>'asOf',w.day)>=w.day
           ORDER BY w.day DESC LIMIT 1
         ) prev ON TRUE
         WHERE ($1::text IS NULL OR e.symbol=$1) ORDER BY e.symbol",
        params![symbol, reference(rules.daily.reference), reference(rules.weekly.reference)],
        |r| Ok((
            r.get::<_, String>(0)?,
            r.get::<_, Option<String>>(1)?,
            r.get::<_, Option<String>>(2)?,
            r.get::<_, i64>(3)? != 0,
            r.get::<_, Option<String>>(4)?,
            r.get::<_, bool>(5)?,
            r.get::<_, Option<String>>(6)?,
        )),
    )?;
    values
        .into_iter()
        .map(
            |(entry, checked_at, checked_for, refresh_failed, latest, alert, previous)| {
                let entry: WatchEntry = serde_json::from_str(&entry)?;
                let mut latest: Option<Observation> =
                    latest.as_deref().map(serde_json::from_str).transpose()?;
                if let Some(observation) = &mut latest {
                    observation.apply_rules(rules);
                }
                let dividend_prices = dividend_prices(latest.as_ref());
                let grid_projection = entry.grid_plan.as_ref().map(GridPlan::project);
                let previous_close = previous
                    .as_deref()
                    .map(serde_json::from_str::<Observation>)
                    .transpose()?
                    .and_then(|mut o| {
                        o.apply_rules(rules);
                        o.previous_close()
                    });
                Ok(WatchRow {
                    screen: None,
                    previous_close,
                    entry,
                    latest,
                    dividend_prices,
                    grid_projection,
                    alert,
                    checked_at,
                    checked_for,
                    refresh_failed,
                })
            },
        )
        .collect()
}
impl Database {
    pub fn watch_dividends(&self, symbol: &str) -> AppResult<Option<DividendHistory>> {
        self.conn()?.query_json_opt(
            "SELECT payload FROM watch_dividends WHERE symbol=$1",
            [symbol],
        )
    }
    pub fn watch_dividends_all(
        &self,
    ) -> AppResult<std::collections::BTreeMap<String, DividendHistory>> {
        self.conn()?
            .query_rows::<(String, String)>("SELECT symbol, payload FROM watch_dividends", [])?
            .into_iter()
            .map(|(s, p)| Ok((s, serde_json::from_str(&p)?)))
            .collect()
    }
    pub fn watch_entries(&self) -> AppResult<Vec<WatchEntry>> {
        self.conn()?
            .query_json_vec("SELECT payload FROM watch_entries ORDER BY symbol", [])
    }
    pub fn save_watch(&self, input: WatchInput) -> AppResult<WatchEntry> {
        self.save_watch_entry(input, false)
    }
    pub fn add_watch_if_missing(&self, input: WatchInput) -> AppResult<WatchEntry> {
        self.save_watch_entry(input, true)
    }
    fn save_watch_entry(&self, input: WatchInput, if_absent: bool) -> AppResult<WatchEntry> {
        let input = input.normalize()?;
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        let old: Option<WatchEntry> = tx.query_json_opt(
            "SELECT payload FROM watch_entries WHERE symbol=$1",
            [&input.symbol],
        )?;
        reject!(
            old.is_none()
                && tx.query_row("SELECT count(*) FROM watch_entries", [], |r| r
                    .get::<_, i64>(0))?
                    >= MAX_WATCHES as i64,
            "观察名单最多保留 50 家公司"
        );
        if let Some(entry) = old.as_ref().filter(|_| if_absent) {
            return Ok(entry.clone());
        }
        let entry = match old {
            Some(entry) => WatchEntry { input, ..entry },
            None => WatchEntry {
                input,
                created_at: Utc::now().to_rfc3339(),
                pinned: false,
                grid_plan: None,
            },
        };
        tx.execute("INSERT INTO watch_entries(symbol,payload,checked_at,refresh_failed) VALUES ($1,$2,NULL,0) ON CONFLICT(symbol) DO UPDATE SET payload=excluded.payload", params![entry.input.symbol, serde_json::to_string(&entry)?])?;
        tx.commit()?;
        Ok(entry)
    }
    pub fn set_watch_pinned(&self, symbol: &str, pinned: bool) -> AppResult<WatchEntry> {
        self.update_watch_entry(symbol, |entry| entry.pinned = pinned)
    }
    pub fn set_watch_grid(&self, symbol: &str, plan: Option<GridPlan>) -> AppResult<()> {
        if let Some(plan) = &plan {
            plan.validate()?;
        }
        self.update_watch_entry(symbol, |entry| entry.grid_plan = plan)?;
        Ok(())
    }
    fn update_watch_entry(
        &self,
        symbol: &str,
        update: impl FnOnce(&mut WatchEntry),
    ) -> AppResult<WatchEntry> {
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        let original: WatchEntry = tx
            .query_json_opt(
                "SELECT payload FROM watch_entries WHERE symbol=$1",
                [symbol],
            )?
            .ok_or_else(|| AppError::NotFound("观察公司不存在".into()))?;
        let mut entry = original.clone();
        update(&mut entry);
        if entry != original {
            tx.execute(
                "UPDATE watch_entries SET payload=$2 WHERE symbol=$1",
                params![symbol, serde_json::to_string(&entry)?],
            )?;
        }
        tx.commit()?;
        Ok(entry)
    }
    pub fn delete_watch(&self, symbol: &str) -> AppResult<()> {
        self.conn()?
            .execute("DELETE FROM watch_entries WHERE symbol=$1", [symbol])?;
        Ok(())
    }
    pub fn read_watch_alerts(&self, symbol: &str) -> AppResult<()> {
        self.conn()?.execute("UPDATE watch_observations SET read_at=$2 WHERE symbol=$1 AND alert=1 AND read_at IS NULL",params![symbol,Utc::now().to_rfc3339()])?;
        Ok(())
    }
    pub fn watch_board(&self, today: NaiveDate) -> AppResult<WatchBoard> {
        let start = today - Duration::days(today.weekday().num_days_from_monday() as i64);
        let end = start + Duration::days(6);
        let rules = self.watch_rules()?;
        let conn = self.conn()?;
        let rows = watch_rows(&conn, None, &rules)?;
        let weekly = conn.query_json_vec(
            "SELECT COALESCE(summary_payload, (payload::jsonb - 'trends' - 'dividendHistory')::text) FROM watch_observations WHERE day >= $1 AND day <= $2 ORDER BY day,symbol",
            params![start.to_string(), end.to_string()],
        )?;
        Ok(WatchBoard {
            default_rules: Default::default(),
            rows,
            weekly,
            week_start: start.to_string(),
            week_end: end.to_string(),
            rules,
        })
    }
    /// Full evidence is fetched for one existing account entry, never for the whole list.
    pub fn watch_row(&self, symbol: &str) -> AppResult<WatchRow> {
        let symbol = crate::models::market::canonical_symbol(symbol)?;
        let rules = self.watch_rules()?;
        watch_rows(&*self.conn()?, Some(&symbol), &rules)?
            .pop()
            .ok_or_else(|| AppError::NotFound("观察公司不存在".into()))
    }
    pub fn save_watch_observation(
        &self,
        expected: &WatchEntry,
        result: Option<&Observation>,
        checked_at: &str,
        checked_for: NaiveDate,
        dividends: Option<&DividendHistory>,
    ) -> AppResult<()> {
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        let symbol = &expected.input.symbol;
        let current: Option<WatchEntry> = tx.query_json_opt(
            "SELECT payload FROM watch_entries WHERE symbol=$1",
            [symbol],
        )?;
        if current.is_none_or(|e| e.input != expected.input || e.created_at != expected.created_at)
        {
            return Ok(());
        }
        let last_checked: Option<String> = tx.query_row(
            "SELECT checked_at FROM watch_entries WHERE symbol=$1",
            [symbol],
            |r| r.get(0),
        )?;
        if last_checked.and_then(|v| chrono::DateTime::parse_from_rfc3339(&v).ok())
            > chrono::DateTime::parse_from_rfc3339(checked_at).ok()
        {
            return Ok(());
        }
        if let Some(history) = dividends {
            history.validate()?;
            if tx
                .query_json_opt::<DividendHistory>(
                    "SELECT payload FROM watch_dividends WHERE symbol=$1",
                    [symbol],
                )?
                .is_some_and(|s| s.is_newer_than(history))
            {
                return Ok(());
            }
            tx.execute("INSERT INTO watch_dividends(symbol,payload) VALUES ($1,$2) ON CONFLICT(symbol) DO UPDATE SET payload=excluded.payload WHERE (watch_dividends.payload::jsonb->>'asOf') < (excluded.payload::jsonb->>'asOf') OR ((watch_dividends.payload::jsonb->>'asOf') = (excluded.payload::jsonb->>'asOf') AND (watch_dividends.payload::jsonb->>'fetchedAt')::timestamptz < (excluded.payload::jsonb->>'fetchedAt')::timestamptz)", params![symbol, serde_json::to_string(history)?])?;
        }
        if let Some(observation) = result {
            let rules = rules::load(&tx)?;
            let mut current_observation = observation.clone();
            current_observation.apply_rules(&rules);
            let observation = &current_observation;
            let mut previous: Option<Observation> = tx.query_json_opt(
                "SELECT payload FROM watch_observations WHERE symbol=$1 ORDER BY day DESC LIMIT 1",
                [symbol],
            )?;
            if previous
                .as_ref()
                .is_some_and(|p| p.observed_on > observation.observed_on)
            {
                return Ok(());
            }
            let changed = previous.as_mut().is_none_or(|p| {
                p.checked_at.clone_from(&observation.checked_at);
                p != observation
            });
            if changed {
                // Alerts also include same-day corrections. Reuse the latest row in
                // the common case rather than reading a lifetime of observations.
                let valid_status = |mut p: Observation| {
                    p.apply_rules(&rules);
                    (p.status != WatchStatus::Incomplete).then_some(p.status)
                };
                let known = match previous {
                    None => None,
                    Some(p) => {
                        let day = p.observed_on.clone();
                        if let Some(status) = valid_status(p) {
                            Some(status)
                        } else {
                            tx.query_json_vec::<Observation>(
                                "SELECT COALESCE(summary_payload, (payload::jsonb - 'trends' - 'dividendHistory')::text) FROM watch_observations WHERE symbol=$1 AND day<$2 ORDER BY day DESC",
                                params![symbol,day],
                            )?.into_iter().find_map(valid_status)
                        }
                    }
                };
                let alert = observation.status != WatchStatus::Incomplete
                    && known.map_or(observation.status == WatchStatus::Attention, |status| {
                        status != observation.status
                    });
                let summary = summary_payload(observation)?;
                tx.execute(
                    "INSERT INTO watch_observations(symbol,day,payload,summary_payload,alert,read_at) VALUES ($1,$2,$3,$4,$5,NULL) ON CONFLICT(symbol,day) DO UPDATE SET payload=excluded.payload, summary_payload=excluded.summary_payload, alert=GREATEST(watch_observations.alert,excluded.alert), read_at=CASE WHEN excluded.alert=1 THEN NULL ELSE watch_observations.read_at END",
                    params![symbol, observation.observed_on, serde_json::to_string(observation)?, summary, i64::from(alert)],
                )?;
            }
        }
        tx.execute("UPDATE watch_entries SET checked_at=$2,refresh_failed=$3,checked_for=$4 WHERE symbol=$1", params![symbol, checked_at, i64::from(result.is_none()), checked_for.to_string()])?;
        tx.commit()?;
        Ok(())
    }
}
pub(super) fn validate(conn: &crate::storage::Connection) -> AppResult<()> {
    rules::load(conn)?;
    let entries =
        conn.query_rows::<(String, String)>("SELECT symbol,payload FROM watch_entries", [])?;
    reject!(entries.len() > MAX_WATCHES, "观察名单超出上限");
    for (symbol, payload) in entries {
        let entry: WatchEntry = serde_json::from_str(&payload)?;
        reject!(
            entry.input.clone().normalize()? != entry.input
                || symbol != entry.input.symbol
                || chrono::DateTime::parse_from_rfc3339(&entry.created_at).is_err(),
            "观察名单备份无效"
        );
        if let Some(plan) = entry.grid_plan {
            plan.validate()?;
        }
    }
    let rows = conn.query_all(
        "SELECT symbol,day,payload,alert,read_at FROM watch_observations",
        [],
        |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, Option<String>>(4)?,
            ))
        },
    )?;
    for (symbol, day, payload, alert, read_at) in rows {
        let value: Observation = serde_json::from_str(&payload)?;
        value.rules.validate()?;
        reject!(
            symbol != value.symbol
                || day != value.observed_on
                || NaiveDate::parse_from_str(&day, "%Y-%m-%d").is_err()
                || ![0, 1].contains(&alert)
                || read_at.is_some_and(|v| chrono::DateTime::parse_from_rfc3339(&v).is_err())
                || chrono::DateTime::parse_from_rfc3339(&value.checked_at).is_err(),
            "观察历史备份无效"
        );
        let summary = summary_payload(&value)?;
        conn.execute(
            "UPDATE watch_observations SET summary_payload=$3 WHERE symbol=$1 AND day=$2 AND summary_payload IS NULL",
            params![symbol, day, summary],
        )?;
    }
    for history in
        conn.query_json_vec::<DividendHistory>("SELECT payload FROM watch_dividends", [])?
    {
        history.validate()?;
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::watch::{evaluate, tests::market_fixture};
    #[test]
    fn compares_distinct_valid_closes_under_current_rules_without_rewriting_history() {
        use crate::models::watch::{rules::WatchRules, WatchIssue};
        let url = std::env::var("MARIO_TEST_DATABASE_URL").unwrap();
        let db = Database::postgres(&url, &uuid::Uuid::new_v4().to_string()).unwrap();
        let entry = db
            .save_watch(WatchInput {
                symbol: "600900.SS".into(),
                name: "观察".into(),
                thesis: "".into(),
            })
            .unwrap();
        let symbol = entry.input.symbol.as_str();
        let (data, day) = market_fixture();
        let mut o = evaluate(
            &Default::default(),
            symbol,
            &data,
            day,
            "2026-07-03T12:00:00Z".into(),
        );
        let save = |o: &Observation| {
            db.save_watch_observation(
                &entry,
                Some(o),
                &o.checked_at,
                o.observed_on.parse().unwrap(),
                None,
            )
            .unwrap()
        };
        o.observed_on = "2026-07-01".into();
        o.dividend_per_share = Some("4.90".into());
        o.yield_pct = Some(4.9);
        save(&o);
        assert!(db.watch_row(symbol).unwrap().previous_close.is_none());
        o.observed_on = "2026-07-02".into();
        o.issues.push(WatchIssue::WeeklyHistoryIncomplete);
        save(&o);
        let incomplete = db.watch_row(symbol).unwrap();
        assert_eq!(incomplete.latest.unwrap().status, WatchStatus::Incomplete);
        assert_eq!(incomplete.previous_close.unwrap().day, "2026-07-01");
        o.observed_on = "2026-07-03".into();
        o.issues.clear();
        o.dividend_per_share = Some("5.25".into());
        o.yield_pct = Some(5.25);
        save(&o);
        o.checked_at = "2026-07-03T12:30:00Z".into();
        o.weekly.as_mut().unwrap().middle = 99.0;
        save(&o);
        let row = db.watch_board(day).unwrap().rows.remove(0);
        let prev = row.previous_close.unwrap();
        assert_eq!(prev.day, "2026-07-01");
        assert_eq!(prev.checks, [false, true, true]);
        assert_eq!(
            row.latest.unwrap().valid_checks(),
            Some([true, true, false])
        );
        let mut relaxed = WatchRules {
            min_yield_bps: 490,
            ..Default::default()
        };
        relaxed.weekly.offset_bps = 200;
        db.save_watch_rules(relaxed, Default::default()).unwrap();
        let row = db.watch_row(symbol).unwrap();
        assert_eq!(row.previous_close.unwrap().checks, [true; 3]);
        assert_eq!(row.latest.unwrap().valid_checks(), Some([true; 3]));
        assert!(!row.alert);
        db.save_watch_observation(
            &entry,
            None,
            "2026-07-06T12:00:00Z",
            "2026-07-06".parse().unwrap(),
            None,
        )
        .unwrap();
        let retained = db.watch_row(symbol).unwrap();
        assert!(retained.refresh_failed);
        assert_eq!(retained.latest.unwrap().observed_on, "2026-07-03");
        let conn = db.conn().unwrap();
        let history = conn
            .query_json_vec::<Observation>(
                "SELECT payload FROM watch_observations ORDER BY day",
                [],
            )
            .unwrap();
        assert_eq!(history.len(), 3);
        assert_eq!(history[0].valid_checks(), Some([false, true, true]));
        assert_eq!(history[2].valid_checks(), Some([true, true, false]));
    }
    #[test]
    fn summary_payload_persists_and_migrates_from_v23() {
        let url = std::env::var("MARIO_TEST_DATABASE_URL").unwrap();
        let user_id = uuid::Uuid::new_v4().to_string();
        let db = Database::postgres(&url, &user_id).unwrap();
        let entry = db
            .save_watch(WatchInput {
                symbol: "600036.SS".into(),
                name: "测试公司".into(),
                thesis: "长期研究".into(),
            })
            .unwrap();
        let (data, day) = market_fixture();
        let obs = evaluate(
            &Default::default(),
            &entry.input.symbol,
            &data,
            day,
            "2026-07-03T12:00:00Z".into(),
        );
        db.save_watch_observation(&entry, Some(&obs), &obs.checked_at, day, None)
            .unwrap();
        {
            let conn = db.conn().unwrap();
            let raw: Option<String> = conn
                .query_row(
                    "SELECT summary_payload FROM watch_observations WHERE symbol=$1 AND day=$2",
                    params![entry.input.symbol.as_str(), day.to_string()],
                    |r| r.get(0),
                )
                .unwrap();
            let v: serde_json::Value = serde_json::from_str(raw.as_deref().unwrap()).unwrap();
            assert!(v.get("trends").is_none() && v.get("dividendHistory").is_none());
            conn.execute_batch(
                "UPDATE watch_observations SET summary_payload = NULL;
                 DROP INDEX IF EXISTS idx_watch_observations_day_symbol;
                 UPDATE data_revision SET schema_version = 23 WHERE id = 1;",
            )
            .unwrap();
        }
        drop(db);
        let migrated = Database::postgres(&url, &user_id).unwrap();
        let conn = migrated.conn().unwrap();
        let ver: i64 = conn
            .query_row(
                "SELECT schema_version FROM data_revision WHERE id = 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(ver, super::super::schema::POSTGRES_SCHEMA_VERSION);
        let has_idx: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM pg_indexes WHERE schemaname=current_schema() AND indexname='idx_watch_observations_day_symbol')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(has_idx);
        drop(conn);
        assert!(migrated.watch_board(day).unwrap().rows[0]
            .latest
            .as_ref()
            .unwrap()
            .trends
            .is_none());
        assert!(migrated
            .watch_row(&entry.input.symbol)
            .unwrap()
            .latest
            .unwrap()
            .trends
            .is_some());
    }
}
