//! Shared company directory and public latest observations; never opens a tenant schema.
use crate::models::watch::catalog::{Catalog, CatalogSnapshot};
use crate::storage::{params, Connection, ManagedConn, OptionalRow};
use crate::AppResult;
use std::collections::BTreeMap;
use std::sync::RwLock;
use std::time::{Duration, Instant};
const SUMMARIES_CACHE_TTL: Duration = Duration::from_secs(30);
st! { pub(crate) struct PublicWatch { db: ManagedConn, summaries_cache: RwLock<Option<(BTreeMap<String, CatalogSnapshot>, Instant)>> } }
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
            summaries_cache: RwLock::new(None),
        })
    }
    pub fn catalog(&self) -> AppResult<(Catalog, i64)> {
        let (payload, revision): (String, i64) = self.db.read(|c| {
            c.query_row(
                "SELECT payload,revision FROM watch_catalog WHERE id=1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
        })?;
        Ok((Catalog::parse(&payload)?, revision))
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
        self.invalidate_summaries();
        Ok(())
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
    pub fn summaries(&self) -> AppResult<BTreeMap<String, CatalogSnapshot>> {
        if let Some((cached, at)) = self
            .summaries_cache
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
        {
            if at.elapsed() < SUMMARIES_CACHE_TTL {
                return Ok(cached.clone());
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
        *self
            .summaries_cache
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) =
            Some((map.clone(), Instant::now()));
        Ok(map)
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
