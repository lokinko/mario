//! Shared public market facts. Never reads tenant schemas, holdings or accounts.
use crate::models::market::{dividends::DividendHistory, securities::normalize_a_share_identity};
use crate::storage::{params, Connection, ManagedConn, OptionalRow};
use crate::AppResult;
pub(crate) struct PublicDividends(ManagedConn);
impl PublicDividends {
    pub fn postgres(url: &str, seeds: &[(String, DividendHistory)]) -> AppResult<Self> {
        let mut connection = Connection::postgres(url, "mario_market")?;
        let tx = connection.transaction()?;
        tx.execute_batch(
            "SELECT pg_advisory_xact_lock(hashtextextended(current_schema(),0));
            CREATE TABLE IF NOT EXISTS dividend_histories (symbol TEXT PRIMARY KEY, payload TEXT NOT NULL);",
        )?;
        let existing: std::collections::HashMap<String, (String, String)> = tx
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
        Ok(Self(ManagedConn::new(connection, url, "mario_market")))
    }
    pub fn get(&self, symbol: &str) -> AppResult<Option<DividendHistory>> {
        let payload: Option<String> = self.0.read(|c| {
            c.query_row(
                "SELECT payload FROM dividend_histories WHERE symbol=$1",
                [symbol],
                |r| r.get(0),
            )
            .optional()
        })?;
        payload
            .as_deref()
            .map(|p| {
                let history: DividendHistory = serde_json::from_str(p)?;
                history.validate()?;
                Ok(history)
            })
            .transpose()
    }
    pub fn save(&self, symbol: &str, history: &DividendHistory) -> AppResult<()> {
        save(&self.0.conn()? as &Connection, symbol, history)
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
