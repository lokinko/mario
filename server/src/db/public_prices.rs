//! Shared public price revisions and refresh leases. Never reads tenant data.
use crate::models::market::canonical_symbol;
use crate::models::market::history::{LatestPriceQuote, PriceHistory};
use crate::storage::{params, ManagedConn, ManagedGuard};
use crate::AppResult;
use std::collections::HashMap;
use std::sync::RwLock;
use std::time::{Duration, Instant};
mod monitor;
const REQUEST_TTL_MS: i64 = 172_800_000;
const QUOTE_CACHE_HIT_TTL: Duration = Duration::from_secs(60);
const QUOTE_CACHE_MISS_TTL: Duration = Duration::from_secs(10);
const REGISTER_THROTTLE: Duration = Duration::from_secs(600);
st! {
    pub(crate) struct PriceState { pub history: Option<PriceHistory>, pub attempted_at: i64, pub lease_until: i64, pub last_error: String }
    pub(crate) struct PublicPrices { db: ManagedConn, quote_cache: RwLock<HashMap<String, (Option<LatestPriceQuote>, Instant)>>, registered_at: RwLock<HashMap<String, Instant>> }
}
impl PublicPrices {
    pub fn postgres(url: &str) -> AppResult<Self> {
        Self::open(url, "mario_market")
    }
    fn open(url: &str, schema: &str) -> AppResult<Self> {
        let db = ManagedConn::open(
            url,
            schema,
            r#"SELECT pg_advisory_xact_lock(hashtextextended(current_schema(),0)); CREATE TABLE IF NOT EXISTS price_histories ( symbol TEXT PRIMARY KEY, payload TEXT, attempted_at BIGINT NOT NULL DEFAULT 0, lease_until BIGINT NOT NULL DEFAULT 0, lease_token TEXT NOT NULL DEFAULT '', last_error TEXT NOT NULL DEFAULT '', requested_at BIGINT NOT NULL DEFAULT 0 ); CREATE TABLE IF NOT EXISTS price_universe(id INTEGER PRIMARY KEY CHECK(id=1),payload TEXT,attempted_at BIGINT NOT NULL DEFAULT 0,lease_until BIGINT NOT NULL DEFAULT 0,lease_token TEXT NOT NULL DEFAULT '',last_error TEXT NOT NULL DEFAULT ''); INSERT INTO price_universe(id) VALUES(1) ON CONFLICT DO NOTHING; CREATE TABLE IF NOT EXISTS price_fetch_days(day TEXT NOT NULL,symbol TEXT NOT NULL,attempts BIGINT NOT NULL DEFAULT 0,successes BIGINT NOT NULL DEFAULT 0,PRIMARY KEY(day,symbol)); CREATE TABLE IF NOT EXISTS price_monitor_days(day TEXT PRIMARY KEY,payload TEXT NOT NULL); ALTER TABLE price_histories ADD COLUMN IF NOT EXISTS coverage TEXT; UPDATE price_histories AS p SET coverage=jsonb_build_object( 'windowStart',h."windowStart",'completedThrough',h."completedThrough",
              'adjustmentAnchor',h."adjustmentAnchor",'fetchedAt',h."fetchedAt",
              'providerName',h."providerName",'firstOn',h.bars->0->>'day', 'bars',jsonb_array_length(h.bars),'missingCloseValues',EXISTS( SELECT 1 FROM jsonb_array_elements(h.bars) AS b WHERE b->>'rawClose' IS NULL OR b->>'adjustedClose' IS NULL ),'currency',coalesce(h.currency,''),'instrumentType',coalesce(h."instrumentType",''))::text FROM (SELECT symbol,payload FROM price_histories WHERE payload IS NOT NULL AND (coverage IS NULL OR coverage::jsonb->>'fetchedAt' IS DISTINCT FROM payload::jsonb->>'fetchedAt' OR NOT jsonb_exists(coverage::jsonb,'instrumentType'))) AS old CROSS JOIN LATERAL jsonb_to_record(old.payload::jsonb) AS h( "windowStart" TEXT,"completedThrough" TEXT,"adjustmentAnchor" TEXT,"fetchedAt" TEXT,"providerName" TEXT,bars JSONB,
              currency TEXT,"instrumentType" TEXT
          ) WHERE p.symbol=old.symbol;
          ALTER TABLE price_histories ADD COLUMN IF NOT EXISTS latest_quote TEXT;"#,
        )?;
        Ok(Self {
            db,
            quote_cache: RwLock::new(HashMap::new()),
            registered_at: RwLock::new(HashMap::new()),
        })
    }
    fn conn(&self) -> AppResult<ManagedGuard<'_>> {
        Ok(self.db.conn()?)
    }
    pub fn state(&self, symbol: &str) -> AppResult<Option<PriceState>> {
        let row = self.db.read(|c| {
            c.query_opt("SELECT payload,attempted_at,lease_until,last_error FROM price_histories WHERE symbol=$1", [symbol], |r| Ok((r.get::<_, Option<String>>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, String>(3)?)))
        })?;
        row.map(|(payload, attempted_at, lease_until, last_error)| {
            let history = payload
                .map(|p| serde_json::from_str::<PriceHistory>(&p))
                .transpose()?;
            if let Some(h) = &history {
                h.validate()?;
                reject!(h.symbol != symbol, "公共行情证券身份不一致");
            }
            Ok(PriceState {
                history,
                attempted_at,
                lease_until,
                last_error,
            })
        })
        .transpose()
    }
    pub fn latest_quote(&self, symbol: &str) -> AppResult<Option<LatestPriceQuote>> {
        if let Some((val, at)) = self
            .quote_cache
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(symbol)
        {
            if at.elapsed()
                < if val.is_some() {
                    QUOTE_CACHE_HIT_TTL
                } else {
                    QUOTE_CACHE_MISS_TTL
                }
            {
                return Ok(val.clone());
            }
        }
        let row = self.db.read(|c| {
            c.query_opt("SELECT latest_quote, CASE WHEN latest_quote IS NULL THEN payload ELSE NULL END FROM price_histories WHERE symbol=$1", [symbol], |r| Ok((r.get::<_, Option<String>>(0)?, r.get::<_, Option<String>>(1)?)))
        })?;
        let quote = match row {
            Some((Some(raw), _)) => {
                let parsed: LatestPriceQuote = serde_json::from_str(&raw)?;
                reject!(parsed.symbol != symbol, "公共行情证券身份不一致");
                Some(parsed)
            }
            Some((None, Some(payload))) => {
                let history: PriceHistory = serde_json::from_str(&payload)?;
                history.validate()?;
                reject!(history.symbol != symbol, "公共行情证券身份不一致");
                let summary = LatestPriceQuote::from_history(&history);
                if let Some(s) = summary.as_ref().and_then(|s| serde_json::to_string(s).ok()) {
                    let _ = self.conn().and_then(|c| Ok(c.execute("UPDATE price_histories SET latest_quote=$2 WHERE symbol=$1 AND latest_quote IS NULL", params![symbol, s])?));
                }
                summary
            }
            _ => None,
        };
        self.quote_cache
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(symbol.to_owned(), (quote.clone(), Instant::now()));
        Ok(quote)
    }
    pub fn register_throttled(&self, symbol: &str) -> AppResult<()> {
        reject!(
            canonical_symbol(symbol)? != symbol,
            "公共行情需要规范证券代码"
        );
        if self
            .registered_at
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(symbol)
            .is_some_and(|s| s.elapsed() < REGISTER_THROTTLE)
        {
            return Ok(());
        }
        self.register(symbol)
    }
    pub fn register(&self, symbol: &str) -> AppResult<()> {
        reject!(
            canonical_symbol(symbol)? != symbol,
            "公共行情需要规范证券代码"
        );
        self.conn()?.execute("INSERT INTO price_histories(symbol,requested_at) VALUES($1,$2) ON CONFLICT(symbol) DO UPDATE SET requested_at=excluded.requested_at", params![symbol, chrono::Utc::now().timestamp_millis()])?;
        self.registered_at
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(symbol.to_owned(), Instant::now());
        Ok(())
    }
    pub fn symbols(&self) -> AppResult<Vec<String>> {
        self.conn()?.execute("INSERT INTO price_histories(symbol) SELECT value->>'symbol' FROM price_universe,jsonb_array_elements(payload::jsonb->'members') UNION SELECT '000001.SS' WHERE EXISTS(SELECT 1 FROM price_universe WHERE payload IS NOT NULL) ON CONFLICT DO NOTHING", [])?;
        Ok(self.conn()?.query_all(
            "SELECT symbol FROM price_histories WHERE requested_at >= $1 OR (symbol='000001.SS' AND EXISTS(SELECT 1 FROM price_universe WHERE payload IS NOT NULL)) OR symbol IN (SELECT value->>'symbol' FROM price_universe,jsonb_array_elements(payload::jsonb->'members')) ORDER BY attempted_at,symbol",
            [chrono::Utc::now().timestamp_millis() - REQUEST_TTL_MS],
            |r| r.get::<_, String>(0),
        )?)
    }
    pub fn claim(&self, symbol: &str, now: i64, token: &str) -> AppResult<bool> {
        reject!(
            canonical_symbol(symbol)? != symbol,
            "公共行情需要规范证券代码"
        );
        let mut c = self.conn()?;
        let tx = c.transaction()?;
        tx.execute(
            "INSERT INTO price_histories(symbol) VALUES($1) ON CONFLICT(symbol) DO NOTHING",
            [symbol],
        )?;
        let claimed = tx.execute("UPDATE price_histories SET attempted_at=$2,lease_until=$2+120000,lease_token=$3 WHERE symbol=$1 AND lease_until<=$2 AND attempted_at<=$2-60000", params![symbol, now, token])? > 0;
        if claimed {
            Self::record_attempt(&tx, symbol, now)?;
        }
        tx.commit()?;
        Ok(claimed)
    }
    pub fn finish(
        &self,
        symbol: &str,
        token: &str,
        result: &AppResult<PriceHistory>,
    ) -> AppResult<()> {
        self.finish_at(symbol, token, result, chrono::Utc::now().timestamp_millis())
    }
    pub(crate) fn finish_at(
        &self,
        symbol: &str,
        token: &str,
        result: &AppResult<PriceHistory>,
        completed_at: i64,
    ) -> AppResult<()> {
        let mut c = self.conn()?;
        let tx = c.transaction()?;
        if Self::owned_attempt(&tx, symbol, token)?.is_none() {
            return Ok(());
        }
        match result {
            Ok(h) => {
                h.validate()?;
                reject!(h.symbol != symbol, "公共行情写入证券不一致");
                let latest = LatestPriceQuote::from_history(h);
                let latest_json = latest.as_ref().map(serde_json::to_string).transpose()?;
                let accepted = tx.execute("UPDATE price_histories SET payload=$3,coverage=$6,latest_quote=$7,lease_until=0,lease_token='',last_error='' WHERE symbol=$1 AND lease_token=$2 AND (payload IS NULL OR ((payload::jsonb->>'completedThrough') <= $4 AND (payload::jsonb->>'adjustmentAnchor') <= $5))", params![symbol, token, serde_json::to_string(h)?, h.completed_through.to_string(), h.adjustment_anchor.to_string(), serde_json::to_string(&monitor::PriceCoverage::from(h))?, latest_json])?;
                if accepted > 0 {
                    Self::record_success(&tx, symbol, completed_at)?;
                } else {
                    tx.execute("UPDATE price_histories SET lease_until=0,lease_token='',last_error='来源日期倒退，保留较新价格' WHERE symbol=$1 AND lease_token=$2", params![symbol, token])?;
                }
                tx.commit()?;
                if accepted > 0 {
                    self.quote_cache
                        .write()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .insert(symbol.to_owned(), (latest, Instant::now()));
                }
                return Ok(());
            }
            Err(error) => {
                tx.execute("UPDATE price_histories SET lease_until=0,lease_token='',last_error=$3 WHERE symbol=$1 AND lease_token=$2", params![symbol, token, error.to_string()])?;
            }
        }
        tx.commit()?;
        Ok(())
    }
    #[cfg(test)]
    pub(crate) fn test() -> Self {
        Self::open(
            &std::env::var("MARIO_TEST_DATABASE_URL").unwrap(),
            &format!("market_prices_{}", uuid::Uuid::new_v4().simple()),
        )
        .unwrap()
    }
}
