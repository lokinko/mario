//! Shared public market facts. Never reads tenant schemas, holdings or accounts.
use crate::models::market::{dividends::DividendHistory, securities::normalize_a_share_identity};
use crate::storage::{params, Connection, ManagedConn, OptionalRow};
use crate::{AppError, AppResult};
use std::collections::{BTreeMap, HashMap};
use std::sync::{atomic::AtomicUsize, RwLock};
use std::time::{Duration, Instant};
const CACHE_TTL: Duration = Duration::from_secs(60);
st! { pub(crate) struct PublicDividends { db: ManagedConn, cache: RwLock<HashMap<String, (Option<DividendHistory>, Instant)>>, query_count: AtomicUsize } }
impl PublicDividends {
    pub fn postgres(url: &str, seeds: &[(String, DividendHistory)]) -> AppResult<Self> {
        Self::open(url, "mario_market", seeds)
    }
    fn open(url: &str, schema: &str, seeds: &[(String, DividendHistory)]) -> AppResult<Self> {
        let mut connection = Connection::postgres(url, schema)?;
        let tx = connection.transaction()?;
        tx.execute_batch(
            "SELECT pg_advisory_xact_lock(hashtextextended(current_schema(),0));
            CREATE TABLE IF NOT EXISTS dividend_histories (symbol TEXT PRIMARY KEY, payload TEXT NOT NULL);",
        )?;
        let existing: HashMap<String, (String, String)> = tx
            .query_all(
                "SELECT symbol, COALESCE(payload::jsonb->>'asOf',''), COALESCE(payload::jsonb->>'fetchedAt','') FROM dividend_histories",
                [],
                |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))),
            )?
            .into_iter()
            .collect();
        for (symbol, history) in seeds {
            let as_of = history.basis.as_of.to_string();
            if existing
                .get(symbol)
                .is_some_and(|(a, f)| *a > as_of || (*a == as_of && *f >= history.basis.fetched_at))
            {
                continue;
            }
            save(&tx, symbol, history)?;
        }
        tx.commit()?;
        Ok(Self {
            db: ManagedConn::new(connection, url, schema),
            cache: RwLock::new(HashMap::new()),
            query_count: AtomicUsize::new(0),
        })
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
        let payload: Option<String> = self.db.read(|c| {
            c.query_row(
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
            let rows = self.db.read(|c| {
                c.query_all(
                    "SELECT symbol, payload FROM dividend_histories WHERE symbol = ANY($1)",
                    params![missing.as_slice()],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
                )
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
        save(&self.db.conn()? as &Connection, symbol, history)?;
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
    reject!(canonical != symbol, "公开分红证券代码须为规范形式");
    history.validate()?;
    connection.execute(
        "INSERT INTO dividend_histories(symbol,payload) VALUES ($1,$2)
        ON CONFLICT(symbol) DO UPDATE SET payload=excluded.payload
        WHERE (dividend_histories.payload::jsonb->>'asOf') < (excluded.payload::jsonb->>'asOf')
           OR ((dividend_histories.payload::jsonb->>'asOf') = (excluded.payload::jsonb->>'asOf')
               AND (dividend_histories.payload::jsonb->>'fetchedAt')::timestamptz < (excluded.payload::jsonb->>'fetchedAt')::timestamptz)",
        params![symbol, serde_json::to_string(history)?],
    )?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::market::dividends::DividendBasis;
    #[test]
    fn get_many_batches_into_one_query_caches_hits_and_invalidates_on_save() {
        let store = PublicDividends::test();
        let mk = |d: (i32, u32, u32), f: &str| DividendHistory {
            basis: DividendBasis {
                as_of: chrono::NaiveDate::from_ymd_opt(d.0, d.1, d.2).unwrap(),
                fetched_at: f.into(),
            },
            sources: vec!["https://example.test/dividends".into()],
            events: vec![],
        };
        let (h1, h2) = (
            mk((2026, 11, 4), "2026-11-04T15:00:00Z"),
            mk((2026, 11, 4), "2026-11-04T15:00:00Z"),
        );
        store.save("600036.SS", &h1).unwrap();
        store.save("601398.SS", &h2).unwrap();
        let syms = vec!["600036.SS".into(), "601398.SS".into(), "600000.SS".into()];
        let first = store.get_many(&syms).unwrap();
        assert_eq!((store.query_count(), first.len()), (1, 2));
        assert_eq!(store.get_many(&syms).unwrap(), first);
        assert_eq!(store.query_count(), 1);
        let newer = mk((2026, 11, 6), "2026-11-06T15:00:00Z");
        store.save("600036.SS", &newer).unwrap();
        let third = store.get_many(&syms).unwrap();
        assert_eq!(
            (store.query_count(), third.get("600036.SS")),
            (2, Some(&newer))
        );
    }
}
