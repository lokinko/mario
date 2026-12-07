//! Shared public market facts. Never reads tenant schemas, holdings or accounts.
use crate::{
    models::market::{dividends::DividendHistory, securities::normalize_a_share_identity},
    storage::{params, Connection, OptionalRow},
    AppError, AppResult,
};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Mutex, RwLock};
use std::time::{Duration, Instant};

const HEALTH_CHECK_INTERVAL: Duration = Duration::from_secs(5);
const CACHE_TTL: Duration = Duration::from_secs(60);

struct PooledConn {
    connection: Connection,
    last_ok: Instant,
}
impl std::ops::Deref for PooledConn {
    type Target = Connection;
    fn deref(&self) -> &Connection {
        &self.connection
    }
}
impl std::ops::DerefMut for PooledConn {
    fn deref_mut(&mut self) -> &mut Connection {
        &mut self.connection
    }
}

pub(crate) struct PublicDividends {
    connection: Mutex<PooledConn>,
    cache: RwLock<HashMap<String, (Option<DividendHistory>, Instant)>>,
    query_count: std::sync::atomic::AtomicUsize,
    url: String,
    schema: String,
}

impl PublicDividends {
    pub fn postgres(url: &str, seeds: &[(String, DividendHistory)]) -> AppResult<Self> {
        Self::open(url, "mario_market", seeds)
    }

    fn open(url: &str, schema: &str, seeds: &[(String, DividendHistory)]) -> AppResult<Self> {
        let mut connection = Connection::postgres(url, schema)?;
        let tx = connection.transaction()?;
        tx.execute_batch(
            "SELECT pg_advisory_xact_lock(hashtextextended(current_schema(),0));
            CREATE TABLE IF NOT EXISTS dividend_histories (
                symbol TEXT PRIMARY KEY, payload TEXT NOT NULL
            );",
        )?;
        for (symbol, history) in seeds {
            save(&tx, symbol, history)?;
        }
        tx.commit()?;
        Ok(Self {
            connection: Mutex::new(PooledConn {
                connection,
                last_ok: Instant::now(),
            }),
            cache: RwLock::new(HashMap::new()),
            query_count: std::sync::atomic::AtomicUsize::new(0),
            url: url.into(),
            schema: schema.into(),
        })
    }

    fn conn(&self) -> AppResult<std::sync::MutexGuard<'_, PooledConn>> {
        let mut guard = self
            .connection
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // Recover before a new operation after a database restart. Never replay a write.
        if guard.last_ok.elapsed() >= HEALTH_CHECK_INTERVAL {
            if guard
                .connection
                .query_row("SELECT 1", [], |r| r.get::<_, i64>(0))
                .is_err()
            {
                guard.connection = Connection::postgres(&self.url, &self.schema)?;
            }
            guard.last_ok = Instant::now();
        }
        Ok(guard)
    }

    fn read_with_recovery<T>(
        &self,
        mut f: impl FnMut(&Connection) -> crate::storage::Result<T>,
    ) -> crate::storage::Result<T> {
        let mut guard = self
            .connection
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match f(&guard.connection) {
            Ok(value) => {
                guard.last_ok = Instant::now();
                Ok(value)
            }
            Err(error) if error.is_connection_broken() => {
                guard.connection = Connection::postgres(&self.url, &self.schema)?;
                let value = f(&guard.connection)?;
                guard.last_ok = Instant::now();
                Ok(value)
            }
            Err(error) => Err(error),
        }
    }

    pub fn get(&self, symbol: &str) -> AppResult<Option<DividendHistory>> {
        if let Some((cached, at)) = self
            .cache
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(symbol)
        {
            if at.elapsed() < CACHE_TTL {
                return Ok(cached.clone());
            }
        }
        self.query_count
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let payload: Option<String> = self.read_with_recovery(|connection| {
            connection
                .query_row(
                    "SELECT payload FROM dividend_histories WHERE symbol=$1",
                    [symbol],
                    |r| r.get(0),
                )
                .optional()
        })?;
        let history = payload
            .as_deref()
            .map(|p| {
                let history: DividendHistory = serde_json::from_str(p)?;
                history.validate()?;
                Ok::<_, AppError>(history)
            })
            .transpose()?;
        self.cache
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(symbol.to_owned(), (history.clone(), Instant::now()));
        Ok(history)
    }

    pub fn get_many(&self, symbols: &[String]) -> AppResult<BTreeMap<String, DividendHistory>> {
        if symbols.is_empty() {
            return Ok(BTreeMap::new());
        }
        let mut results = BTreeMap::new();
        let mut missing = Vec::new();
        {
            let cache = self
                .cache
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            for symbol in symbols {
                if let Some((cached, at)) = cache.get(symbol) {
                    if at.elapsed() < CACHE_TTL {
                        if let Some(history) = cached {
                            results.insert(symbol.clone(), history.clone());
                        }
                        continue;
                    }
                }
                missing.push(symbol.clone());
            }
        }
        missing.sort();
        missing.dedup();
        if !missing.is_empty() {
            self.query_count
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let rows = self.read_with_recovery(|connection| {
                connection
                    .prepare(
                        "SELECT symbol, payload FROM dividend_histories WHERE symbol = ANY($1)",
                    )?
                    .query_map(params![missing.as_slice()], |r| {
                        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                    })?
                    .collect::<Result<Vec<_>, _>>()
            })?;
            let mut fetched = HashMap::with_capacity(rows.len());
            for (symbol, payload) in rows {
                let history: DividendHistory = serde_json::from_str(&payload)?;
                history.validate()?;
                fetched.insert(symbol, history);
            }
            let now = Instant::now();
            let mut cache = self
                .cache
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            for symbol in missing {
                let history = fetched.remove(&symbol);
                cache.insert(symbol.clone(), (history.clone(), now));
                if let Some(history) = history {
                    results.insert(symbol, history);
                }
            }
        }
        Ok(results)
    }

    pub fn save(&self, symbol: &str, history: &DividendHistory) -> AppResult<()> {
        let connection = self.conn()?;
        save(&connection, symbol, history)?;
        self.cache
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(symbol);
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn test() -> Self {
        Self::open(
            &std::env::var("MARIO_TEST_DATABASE_URL").unwrap(),
            &format!("market_test_{}", uuid::Uuid::new_v4().simple()),
            &[],
        )
        .unwrap()
    }
    #[cfg(test)]
    pub(crate) fn query_count(&self) -> usize {
        self.query_count.load(std::sync::atomic::Ordering::Relaxed)
    }
}

fn save(connection: &Connection, symbol: &str, history: &DividendHistory) -> AppResult<()> {
    let (canonical, _) = normalize_a_share_identity(symbol, symbol)?;
    if canonical != symbol {
        return Err(AppError::Validation("公开分红证券代码须为规范形式".into()));
    }
    history.validate()?;
    connection.execute("INSERT INTO dividend_histories(symbol,payload) VALUES ($1,$2)
        ON CONFLICT(symbol) DO UPDATE SET payload=excluded.payload
        WHERE (dividend_histories.payload::jsonb->>'asOf') < (excluded.payload::jsonb->>'asOf')
           OR ((dividend_histories.payload::jsonb->>'asOf') = (excluded.payload::jsonb->>'asOf')
               AND (dividend_histories.payload::jsonb->>'fetchedAt')::timestamptz < (excluded.payload::jsonb->>'fetchedAt')::timestamptz)",
        params![symbol, serde_json::to_string(history)?])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::market::dividends::DividendBasis;
    #[test]
    fn public_history_survives_reopen_and_startup_seeds_never_overwrite_newer_facts() {
        let url = std::env::var("MARIO_TEST_DATABASE_URL").unwrap();
        let schema = format!("market_test_{}", uuid::Uuid::new_v4().simple());
        let mut history = DividendHistory {
            basis: DividendBasis {
                as_of: chrono::NaiveDate::from_ymd_opt(2026, 11, 4).unwrap(),
                fetched_at: "2026-11-04T15:00:00Z".into(),
            },
            sources: vec!["https://example.test/dividends".into()],
            events: vec![],
        };
        let store =
            PublicDividends::open(&url, &schema, &[("600036.SS".into(), history.clone())]).unwrap();
        let old = history.clone();
        history.basis.as_of = chrono::NaiveDate::from_ymd_opt(2026, 11, 5).unwrap();
        history.basis.fetched_at = "2026-11-05T15:00:00Z".into();
        store.save("600036.SS", &history).unwrap();
        drop(store);
        let reopened =
            PublicDividends::open(&url, &schema, &[("600036.SS".into(), old.clone())]).unwrap();
        assert_eq!(reopened.get("600036.SS").unwrap(), Some(history.clone()));
        let mut delayed = old;
        delayed.basis.fetched_at = "2026-11-06T15:00:00Z".into();
        reopened.save("600036.SS", &delayed).unwrap();
        assert_eq!(reopened.get("600036.SS").unwrap(), Some(history));
        let mut invalid = delayed;
        invalid.sources.clear();
        assert!(reopened.save("600036.SS", &invalid).is_err());
        assert!(reopened.save("600036.SH", &invalid).is_err());
        let before = reopened.get("600036.SS").unwrap().unwrap();
        assert!(PublicDividends::open(
            &url,
            &schema,
            &[
                ("600000.SS".into(), before.clone()),
                ("600036.SS".into(), invalid),
            ]
        )
        .is_err());
        assert!(reopened.get("600000.SS").unwrap().is_none());
        assert_eq!(reopened.get("600036.SS").unwrap(), Some(before));
        let pid = reopened
            .conn()
            .unwrap()
            .query_row("SELECT pg_backend_pid()", [], |r| r.get::<_, i64>(0))
            .unwrap();
        let admin = Connection::postgres(&url, &schema).unwrap();
        assert!(admin
            .query_row("SELECT pg_terminate_backend($1)", [pid], |r| r
                .get::<_, bool>(0))
            .unwrap());
        for _ in 0..100 {
            if !admin
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM pg_stat_activity WHERE pid=$1)",
                    [pid],
                    |r| r.get::<_, bool>(0),
                )
                .unwrap()
            {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(reopened.get("600036.SS").unwrap().is_some());
        // Verify uncached read also recovers cleanly after backend termination.
        assert!(reopened.get("600001.SS").unwrap().is_none());
    }

    #[test]
    fn get_many_batches_into_one_query_caches_hits_and_invalidates_on_save() {
        let store = PublicDividends::test();
        let make = |as_of: (i32, u32, u32), fetched_at: &str| DividendHistory {
            basis: DividendBasis {
                as_of: chrono::NaiveDate::from_ymd_opt(as_of.0, as_of.1, as_of.2).unwrap(),
                fetched_at: fetched_at.into(),
            },
            sources: vec!["https://example.test/dividends".into()],
            events: vec![],
        };
        let h1 = make((2026, 11, 4), "2026-11-04T15:00:00Z");
        let h2 = make((2026, 11, 4), "2026-11-04T15:00:00Z");
        store.save("600036.SS", &h1).unwrap();
        store.save("601398.SS", &h2).unwrap();
        let symbols = vec![
            "600036.SS".to_string(),
            "601398.SS".to_string(),
            "600000.SS".to_string(),
        ];
        assert_eq!(store.query_count(), 0);
        let first = store.get_many(&symbols).unwrap();
        assert_eq!(store.query_count(), 1);
        assert_eq!(first.len(), 2);
        assert_eq!(first.get("600036.SS"), Some(&h1));
        assert!(!first.contains_key("600000.SS"));

        // Second read serves all symbols (including negative cache for 600000.SS) from memory.
        let second = store.get_many(&symbols).unwrap();
        assert_eq!(store.query_count(), 1);
        assert_eq!(second, first);

        // Saving invalidates only that symbol and reloads it on next read.
        let newer = make((2026, 11, 6), "2026-11-06T15:00:00Z");
        store.save("600036.SS", &newer).unwrap();
        let third = store.get_many(&symbols).unwrap();
        assert_eq!(store.query_count(), 2);
        assert_eq!(third.get("600036.SS"), Some(&newer));
        assert_eq!(third.get("601398.SS"), Some(&h2));
    }
}
