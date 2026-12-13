//! Shared company directory and public latest observations; never opens a tenant schema.
use crate::models::watch::catalog::{Catalog, CatalogSnapshot};
use crate::storage::{params, Connection, ManagedConn, OptionalRow};
use crate::AppResult;
use std::collections::{BTreeMap, HashMap};
use std::sync::{atomic::AtomicUsize, Arc, RwLock};
use std::time::{Duration, Instant};
const SUMMARIES_CACHE_TTL: Duration = Duration::from_secs(30);
const CATALOG_CACHE_TTL: Duration = Duration::from_secs(30);
type SummariesMap = Arc<BTreeMap<String, CatalogSnapshot>>;
type CachedCatalogEntry = (Arc<Catalog>, i64, Arc<HashMap<String, String>>);
st! {
    struct CatalogCache { catalog: Arc<Catalog>, revision: i64, industries: Arc<HashMap<String, String>>, cached_at: Instant }
    pub(crate) struct PublicWatch { db: ManagedConn, catalog_cache: RwLock<Option<CatalogCache>>, summaries_cache: RwLock<Option<(SummariesMap, Instant)>>, catalog_loads: AtomicUsize }
}
impl PublicWatch {
    pub fn postgres(url: &str) -> AppResult<Self> {
        Self::open(url, "mario_market")
    }
    fn open(url: &str, schema: &str) -> AppResult<Self> {
        let mut connection = Connection::postgres(url, schema)?;
        let tx = connection.transaction()?;
        tx.execute_batch(
            "SELECT pg_advisory_xact_lock(hashtextextended(current_schema(),0)); CREATE TABLE IF NOT EXISTS watch_snapshots (symbol TEXT PRIMARY KEY, payload TEXT NOT NULL); CREATE TABLE IF NOT EXISTS watch_catalog (id INTEGER PRIMARY KEY CHECK (id=1), payload TEXT NOT NULL, revision BIGINT NOT NULL, updated_by TEXT, updated_at TEXT);",
        )?;
        let seed = Catalog::bundled()?;
        tx.execute("INSERT INTO watch_catalog(id,payload,revision) VALUES (1,$1,1) ON CONFLICT(id) DO NOTHING", [serde_json::to_string(&seed)?])?;
        let payload: String = tx.query_row(
            "SELECT payload FROM watch_catalog WHERE id=1 FOR UPDATE",
            [],
            |r| r.get(0),
        )?;
        let mut current = Catalog::parse(&payload)?;
        if current.upgrade(&seed)? {
            tx.execute(
                "UPDATE watch_catalog SET payload=$1, revision=revision+1 WHERE id=1",
                [serde_json::to_string(&current)?],
            )?;
        }
        tx.commit()?;
        Ok(Self {
            db: ManagedConn::new(connection, url, schema),
            catalog_cache: RwLock::new(None),
            summaries_cache: RwLock::new(None),
            catalog_loads: AtomicUsize::new(0),
        })
    }
    fn load_catalog_cache(&self) -> AppResult<CachedCatalogEntry> {
        if let Some(c) = self
            .catalog_cache
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
        {
            if c.cached_at.elapsed() < CATALOG_CACHE_TTL {
                return Ok((
                    Arc::clone(&c.catalog),
                    c.revision,
                    Arc::clone(&c.industries),
                ));
            }
        }
        self.catalog_loads
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let (payload, revision): (String, i64) = self.db.read(|c| {
            c.query_row(
                "SELECT payload,revision FROM watch_catalog WHERE id=1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
        })?;
        let parsed = Catalog::parse(&payload)?;
        let industries = Arc::new(
            parsed
                .industries
                .iter()
                .flat_map(|ind| {
                    ind.companies
                        .iter()
                        .map(|co| (co.symbol.clone(), ind.name.clone()))
                })
                .collect(),
        );
        let catalog = Arc::new(parsed);
        *self
            .catalog_cache
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(CatalogCache {
            catalog: Arc::clone(&catalog),
            revision,
            industries: Arc::clone(&industries),
            cached_at: Instant::now(),
        });
        Ok((catalog, revision, industries))
    }
    pub fn catalog_shared(&self) -> AppResult<(Arc<Catalog>, i64)> {
        let (catalog, revision, _) = self.load_catalog_cache()?;
        Ok((catalog, revision))
    }
    pub fn industries(&self) -> AppResult<Arc<HashMap<String, String>>> {
        Ok(self.load_catalog_cache()?.2)
    }
    #[cfg(test)]
    pub(crate) fn catalog_load_count(&self) -> usize {
        self.catalog_loads
            .load(std::sync::atomic::Ordering::Relaxed)
    }
    pub fn save_catalog(&self, catalog: &Catalog, revision: i64, user_id: &str) -> AppResult<()> {
        catalog.validate()?;
        let mut c = self.db.conn()?;
        let tx = c.transaction()?;
        let payload: String = tx.query_row(
            "SELECT payload FROM watch_catalog WHERE id=1 FOR UPDATE",
            [],
            |r| r.get(0),
        )?;
        let old = Catalog::parse(&payload)?;
        fn ids(cat: &Catalog) -> Vec<(&str, &str)> {
            cat.industries
                .iter()
                .map(|i| (i.id.as_str(), i.name.as_str()))
                .collect()
        }
        reject!(
            old.version != catalog.version || ids(&old) != ids(catalog),
            "请保留现有领域，仅维护领域内的公司"
        );
        let changed = tx.execute(
            "UPDATE watch_catalog SET payload=$1,revision=revision+1,updated_by=$2,updated_at=$3 WHERE id=1 AND revision=$4",
            params![serde_json::to_string(catalog)?, user_id, chrono::Utc::now().to_rfc3339(), revision],
        )?;
        reject!(
            changed == 0,
            Conflict,
            "公共目录已被更新，请重新读取后核对；当前草稿已保留"
        );
        tx.commit()?;
        self.invalidate_catalog();
        self.invalidate_summaries();
        Ok(())
    }
    fn invalidate_catalog(&self) {
        *self
            .catalog_cache
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
    }
    fn invalidate_summaries(&self) {
        *self
            .summaries_cache
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
    }
    pub fn complete_sources(
        &self,
        expected: &crate::models::watch::catalog::Company,
        resolved: &crate::models::watch::catalog::Company,
    ) -> AppResult<()> {
        if expected.symbol != resolved.symbol || resolved.sources_checked_on.is_none() {
            return Ok(());
        }
        let mut c = self.db.conn()?;
        let tx = c.transaction()?;
        let payload: String = tx.query_row(
            "SELECT payload FROM watch_catalog WHERE id=1 FOR UPDATE",
            [],
            |r| r.get(0),
        )?;
        let mut catalog = Catalog::parse(&payload)?;
        if let Some(co) = catalog
            .industries
            .iter_mut()
            .flat_map(|i| &mut i.companies)
            .find(|c| *c == expected)
        {
            co.sources.clone_from(&resolved.sources);
            co.sources_checked_on
                .clone_from(&resolved.sources_checked_on);
            catalog.validate()?;
            tx.execute(
                "UPDATE watch_catalog SET payload=$1,revision=revision+1 WHERE id=1",
                [serde_json::to_string(&catalog)?],
            )?;
        }
        tx.commit()?;
        self.invalidate_catalog();
        self.invalidate_summaries();
        Ok(())
    }
    pub fn get(&self, symbol: &str) -> AppResult<CatalogSnapshot> {
        let payload: Option<String> = self
            .db
            .conn()?
            .query_row(
                "SELECT payload FROM watch_snapshots WHERE symbol=$1",
                [symbol],
                |r| r.get(0),
            )
            .optional()?;
        Ok(payload
            .as_deref()
            .map(serde_json::from_str)
            .transpose()?
            .unwrap_or_default())
    }
    /// List facts only; full persisted evidence remains available through `get`.
    pub fn summaries(&self) -> AppResult<SummariesMap> {
        if let Some((cached, at)) = self
            .summaries_cache
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
        {
            if at.elapsed() < SUMMARIES_CACHE_TTL {
                return Ok(Arc::clone(cached));
            }
        }
        let values = self.db.read(|c| {
            c.query_all(
                "SELECT symbol,CASE WHEN payload::jsonb->'latest' <> 'null'::jsonb THEN jsonb_set(payload::jsonb,'{latest}',(payload::jsonb->'latest') - 'trends' - 'dividendHistory')::text ELSE payload END FROM watch_snapshots WHERE symbol IN ( SELECT company->>'symbol' FROM watch_catalog c, LATERAL jsonb_array_elements(c.payload::jsonb->'industries') industry, LATERAL jsonb_array_elements(industry->'companies') company )",
                [],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
            )
        })?;
        let map: BTreeMap<String, CatalogSnapshot> = values
            .into_iter()
            .map(|(symbol, payload)| Ok((symbol, serde_json::from_str(&payload)?)))
            .collect::<AppResult<_>>()?;
        let shared = Arc::new(map);
        *self
            .summaries_cache
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) =
            Some((Arc::clone(&shared), Instant::now()));
        Ok(shared)
    }
    pub fn save(&self, symbol: &str, snapshot: &CatalogSnapshot) -> AppResult<()> {
        self.db.conn()?.execute(
            "INSERT INTO watch_snapshots(symbol,payload) VALUES ($1,$2) ON CONFLICT(symbol) DO UPDATE SET payload=jsonb_set(excluded.payload::jsonb, '{latest}', CASE WHEN watch_snapshots.payload::jsonb->'latest' <> 'null'::jsonb AND (excluded.payload::jsonb->'latest' = 'null'::jsonb OR watch_snapshots.payload::jsonb->'latest'->>'observedOn' > excluded.payload::jsonb->'latest'->>'observedOn' OR (watch_snapshots.payload::jsonb->'latest'->>'observedOn' = excluded.payload::jsonb->'latest'->>'observedOn' AND (watch_snapshots.payload::jsonb->'latest'->>'checkedAt')::timestamptz > (excluded.payload::jsonb->'latest'->>'checkedAt')::timestamptz)) THEN watch_snapshots.payload::jsonb->'latest' ELSE excluded.payload::jsonb->'latest' END)::text WHERE (watch_snapshots.payload::jsonb->>'checkedAt')::timestamptz <= (excluded.payload::jsonb->>'checkedAt')::timestamptz",
            params![symbol, serde_json::to_string(snapshot)?],
        )?;
        self.invalidate_summaries();
        Ok(())
    }
    #[cfg(test)]
    pub(crate) fn test() -> Self {
        Self::open(
            &std::env::var("MARIO_TEST_DATABASE_URL").unwrap(),
            &format!("market_test_{}", uuid::Uuid::new_v4().simple()),
        )
        .unwrap()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn upgrade_advances_revision_once_and_keeps_private_references_and_market_snapshots() {
        use crate::models::watch::{
            catalog::{Company, Industry},
            WatchInput,
        };
        let url = std::env::var("MARIO_TEST_DATABASE_URL").unwrap();
        let schema = format!("market_test_{}", uuid::Uuid::new_v4().simple());
        let symbol = "000001.SZ";
        let db = crate::db::Database::postgres(&url, &uuid::Uuid::new_v4().to_string()).unwrap();
        let private = db
            .save_watch(WatchInput {
                symbol: symbol.into(),
                name: "个人命名".into(),
                thesis: "仅个人可见".into(),
            })
            .unwrap();
        let store = PublicWatch::open(&url, &schema).unwrap();
        let (original, revision) = store.catalog_shared().unwrap();
        let mut legacy = (*original).clone();
        legacy.version = 7;
        legacy.industries.push(Industry {
            id: "dividend-etfs".into(),
            name: "红利 ETF 成分".into(),
            companies: vec![Company {
                symbol: symbol.into(),
                name: "平安银行".into(),
                sources: vec![
                    "https://www.szse.cn/certificate/individual/index.html?code=000001".into(),
                    "https://static.cninfo.com.cn/finalpage/2026/test.PDF".into(),
                ],
                sources_checked_on: Some("2026-11-30".into()),
            }],
        });
        store
            .db
            .conn()
            .unwrap()
            .execute(
                "UPDATE watch_catalog SET payload=$1",
                [serde_json::to_string(&legacy).unwrap()],
            )
            .unwrap();
        store
            .save(
                symbol,
                &CatalogSnapshot {
                    checked_for: Some("2026-11-30".into()),
                    ..Default::default()
                },
            )
            .unwrap();
        drop(store);
        for _ in 0..2 {
            let upgraded = PublicWatch::open(&url, &schema).unwrap();
            let (catalog, rev) = upgraded.catalog_shared().unwrap();
            assert_eq!(catalog.version, 8);
            assert_eq!(rev, revision + 1);
            assert!(!upgraded.industries().unwrap().contains_key(symbol));
            assert!(!upgraded.summaries().unwrap().contains_key(symbol));
            assert_eq!(
                upgraded.get(symbol).unwrap().checked_for.as_deref(),
                Some("2026-11-30")
            );
            assert_eq!(db.watch_row(symbol).unwrap().entry, private);
        }
    }
    #[test]
    fn catalog_and_industries_hit_memory_cache_and_invalidate_on_writes() {
        let store = PublicWatch::test();
        assert_eq!(store.catalog_load_count(), 0);
        let (c1, r1) = store.catalog_shared().unwrap();
        let (c2, r2) = store.catalog_shared().unwrap();
        assert_eq!(r1, r2);
        assert!(Arc::ptr_eq(&c1, &c2));
        let (i1, i2) = (store.industries().unwrap(), store.industries().unwrap());
        assert!(Arc::ptr_eq(&i1, &i2));
        assert_eq!(store.catalog_load_count(), 1);
        let (s1, s2) = (store.summaries().unwrap(), store.summaries().unwrap());
        assert!(Arc::ptr_eq(&s1, &s2));
        let mut updated = (*c1).clone();
        updated.industries[0].companies[0].name = "缓存失效测试公司".into();
        let sym = updated.industries[0].companies[0].symbol.clone();
        store.save_catalog(&updated, r1, "owner").unwrap();
        let (c3, r3) = store.catalog_shared().unwrap();
        assert_eq!((r3, store.catalog_load_count()), (r1 + 1, 2));
        assert_eq!(c3.industries[0].companies[0].name, "缓存失效测试公司");
        let resolved = c3.industries[0].companies[0].clone();
        let mut pending = resolved.clone();
        pending.sources.clear();
        pending.sources_checked_on = None;
        let mut missing = (*c3).clone();
        missing.industries[0].companies[0] = pending.clone();
        store.save_catalog(&missing, r3, "owner").unwrap();
        let (_, r4) = store.catalog_shared().unwrap();
        store.complete_sources(&pending, &resolved).unwrap();
        let (c5, r5) = store.catalog_shared().unwrap();
        assert_eq!((r5, store.catalog_load_count()), (r4 + 1, 4));
        assert_eq!(
            c5.industries[0]
                .companies
                .iter()
                .find(|c| c.symbol == sym)
                .unwrap()
                .sources,
            resolved.sources
        );
    }
}
