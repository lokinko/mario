//! Persistent public collection scope and daily collection outcomes.
use super::PublicPrices;
use crate::models::market::monitor::{PriceCollectionDay, PriceUniverse};
use crate::storage::{params, OptionalRow};
use crate::AppResult;
st! { pub(crate) struct UniverseState { pub universe: Option<PriceUniverse>, pub attempted_at: i64, pub last_error: String } }
dto! {
    pub(crate) struct PriceCoverage { pub window_start: chrono::NaiveDate, pub completed_through: chrono::NaiveDate, pub adjustment_anchor: chrono::NaiveDate, pub fetched_at: String, pub provider_name: String, pub first_on: Option<chrono::NaiveDate>, pub bars: usize, pub missing_close_values: bool, #[serde(default)] pub currency: String, #[serde(default)] pub instrument_type: String }
}
impl From<&crate::models::market::history::PriceHistory> for PriceCoverage {
    fn from(h: &crate::models::market::history::PriceHistory) -> Self {
        Self {
            window_start: h.window_start,
            completed_through: h.completed_through,
            adjustment_anchor: h.adjustment_anchor,
            fetched_at: h.fetched_at.clone(),
            provider_name: h.provider_name.clone(),
            first_on: h.bars.first().map(|b| b.day),
            bars: h.bars.len(),
            missing_close_values: h
                .bars
                .iter()
                .any(|b| b.raw_close.is_none() || b.adjusted_close.is_none()),
            currency: h.currency.clone(),
            instrument_type: h.instrument_type.clone(),
        }
    }
}
st! {
    pub(crate) struct MonitorPrice { pub history: Option<PriceCoverage>, pub tracked: bool, pub attempted_at: i64, pub lease_until: i64, pub last_error: String }
    pub(crate) struct MonitorSnapshot { pub scope: UniverseState, pub prices: Vec<(String, MonitorPrice)>, pub successes: std::collections::BTreeSet<String>, pub daily: Vec<PriceCollectionDay> }
}
impl PublicPrices {
    pub fn claim_universe(&self, now: i64, token: &str) -> AppResult<bool> {
        Ok(self.conn()?.execute("UPDATE price_universe SET attempted_at=$1::bigint,lease_until=$1::bigint+60000,lease_token=$2 WHERE id=1 AND attempted_at<=$1::bigint-CASE WHEN last_error<>'' OR payload IS NULL OR lease_until>0 THEN 300000 ELSE 86400000 END AND lease_until<=$1::bigint", params![now,token])? > 0)
    }
    pub fn finish_universe(&self, token: &str, result: &AppResult<PriceUniverse>) -> AppResult<()> {
        match result {
            Ok(scope) => {
                scope.validate()?;
                let c = self.conn()?;
                let accepted = c.execute("UPDATE price_universe SET payload=$2,lease_until=0,lease_token='',last_error='' WHERE id=1 AND lease_token=$1 AND (payload IS NULL OR payload::jsonb->>'asOf'<=$3)",params![token,serde_json::to_string(scope)?,scope.as_of.to_string()])?;
                if accepted == 0 {
                    c.execute("UPDATE price_universe SET lease_until=0,lease_token='',last_error='成分表日期倒退，保留原范围' WHERE id=1 AND lease_token=$1",[token])?;
                }
            }
            Err(error) => {
                self.conn()?.execute("UPDATE price_universe SET lease_until=0,lease_token='',last_error=$2 WHERE id=1 AND lease_token=$1",params![token,error.to_string()])?;
            }
        }
        Ok(())
    }
    pub fn monitor_snapshot(&self, days: i64, date: &str) -> AppResult<MonitorSnapshot> {
        let mut c = self.conn()?;
        let tx = c.transaction()?;
        tx.execute_batch("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")?;
        let (payload, attempted_at, last_error) = tx.query_row(
            "SELECT payload,attempted_at,last_error FROM price_universe WHERE id=1",
            [],
            |r| Ok((r.get::<_, Option<String>>(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let scope = UniverseState {
            universe: payload
                .map(|s| serde_json::from_str::<PriceUniverse>(&s))
                .transpose()?,
            attempted_at,
            last_error,
        };
        let prices = tx
            .query_all(
                r#"SELECT symbol,coverage,attempted_at,lease_until,last_error,
                    requested_at >= $1 OR (symbol='000001.SS' AND EXISTS(SELECT 1 FROM price_universe WHERE payload IS NOT NULL))
                    OR symbol IN (SELECT value->>'symbol' FROM price_universe,jsonb_array_elements(payload::jsonb->'members'))
                FROM price_histories ORDER BY symbol"#,
                [chrono::Utc::now().timestamp_millis() - super::REQUEST_TTL_MS],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
            )?
            .into_iter()
            .map(|(s, p, attempted_at, lease_until, last_error, tracked)| {
                Ok((s, MonitorPrice { history: p.map(|v| serde_json::from_str(&v)).transpose()?, tracked, attempted_at, lease_until, last_error }))
            })
            .collect::<AppResult<Vec<_>>>()?;
        let successes = tx
            .query_all(
                "SELECT symbol FROM price_fetch_days WHERE day=$1 AND successes>0",
                [date],
                |r| r.get::<_, String>(0),
            )?
            .into_iter()
            .collect();
        let daily = tx.query_json_vec(
            "SELECT payload FROM price_monitor_days WHERE day >= ($1::text::date-($2::bigint-1)::integer)::text ORDER BY day DESC",
            params![date, days],
        )?;
        tx.commit()?;
        Ok(MonitorSnapshot {
            scope,
            prices,
            successes,
            daily,
        })
    }
    pub fn save_monitor_day(&self, day: &PriceCollectionDay) -> AppResult<()> {
        let mut c = self.conn()?;
        let tx = c.transaction()?;
        tx.execute("INSERT INTO price_monitor_days(day,payload) VALUES($1,$2) ON CONFLICT(day) DO UPDATE SET payload=excluded.payload WHERE (price_monitor_days.payload::jsonb->>'updatedAt')::bigint<=(excluded.payload::jsonb->>'updatedAt')::bigint",params![day.date,serde_json::to_string(day)?])?;
        tx.execute(
            "DELETE FROM price_monitor_days WHERE day<($1::text::date-89)::text",
            [day.date.as_str()],
        )?;
        tx.execute(
            "DELETE FROM price_fetch_days WHERE day<($1::text::date-89)::text",
            [day.date.as_str()],
        )?;
        tx.commit()?;
        Ok(())
    }
    pub(super) fn record_attempt(
        tx: &crate::storage::Transaction<'_>,
        symbol: &str,
        now: i64,
    ) -> AppResult<()> {
        tx.execute("INSERT INTO price_fetch_days(day,symbol,attempts) VALUES((to_timestamp($2::double precision/1000) AT TIME ZONE 'Asia/Shanghai')::date::text,$1,1) ON CONFLICT(day,symbol) DO UPDATE SET attempts=price_fetch_days.attempts+1",params![symbol,now])?;
        Ok(())
    }
    pub(super) fn record_success(
        tx: &crate::storage::Transaction<'_>,
        symbol: &str,
        finished_at: i64,
    ) -> AppResult<()> {
        tx.execute("INSERT INTO price_fetch_days(day,symbol,successes) VALUES((to_timestamp($2::double precision/1000) AT TIME ZONE 'Asia/Shanghai')::date::text,$1,1) ON CONFLICT(day,symbol) DO UPDATE SET successes=price_fetch_days.successes+1",params![symbol,finished_at])?;
        Ok(())
    }
    pub(super) fn owned_attempt(
        tx: &crate::storage::Transaction<'_>,
        symbol: &str,
        token: &str,
    ) -> AppResult<Option<i64>> {
        Ok(tx.query_row("SELECT attempted_at FROM price_histories WHERE symbol=$1 AND lease_token=$2 FOR UPDATE",params![symbol,token], |r|r.get(0)).optional()?)
    }
}
