//! Keep successful reports intact on a failed refresh, including across restarts.
use crate::models::market::annuals::{AnnualHistory, AnnualSnapshot};
use crate::storage::{params, ManagedConn};
use crate::AppResult;
use std::collections::BTreeMap;

pub(crate) struct PublicAnnuals(ManagedConn);
impl PublicAnnuals {
    pub fn postgres(url: &str) -> AppResult<Self> {
        Self::open(url, "mario_market")
    }
    fn open(url: &str, schema: &str) -> AppResult<Self> {
        Ok(Self(ManagedConn::open(
            url,
            schema,
            "SELECT pg_advisory_xact_lock(hashtextextended(current_schema(),0));
             CREATE TABLE IF NOT EXISTS annual_snapshots (
               symbol TEXT PRIMARY KEY, payload TEXT, attempted_at BIGINT NOT NULL,
               succeeded_at BIGINT, failed BOOLEAN NOT NULL DEFAULT FALSE);",
        )?))
    }
    pub fn snapshots(&self, symbols: &[String]) -> AppResult<BTreeMap<String, AnnualSnapshot>> {
        if symbols.is_empty() {
            return Ok(BTreeMap::new());
        }
        let rows = self.0.read(|c| {
            c.query_all(
                "SELECT symbol,payload,failed FROM annual_snapshots WHERE symbol=ANY($1)",
                params![symbols],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, Option<String>>(1)?,
                        r.get::<_, bool>(2)?,
                    ))
                },
            )
        })?;
        // A damaged row must not hide other companies' evidence.
        Ok(rows
            .into_iter()
            .map(|(symbol, payload, failed)| {
                let snapshot = match payload.as_deref().map(serde_json::from_str).transpose() {
                    Ok(history) => AnnualSnapshot { history, failed },
                    Err(error) => {
                        tracing::warn!(%symbol, %error, "unreadable cached annual report");
                        AnnualSnapshot {
                            history: None,
                            failed: true,
                        }
                    }
                };
                (symbol, snapshot)
            })
            .collect())
    }
    pub fn claim(&self, symbol: &str, now: i64) -> AppResult<bool> {
        let n = self.0.conn()?.execute(
            "INSERT INTO annual_snapshots(symbol,attempted_at) VALUES($1,$2)
             ON CONFLICT(symbol) DO UPDATE SET attempted_at=excluded.attempted_at
             WHERE annual_snapshots.attempted_at <= $2-1800
             AND (annual_snapshots.succeeded_at IS NULL OR annual_snapshots.succeeded_at <= $2-86400)",
            params![symbol, now],
        )?;
        Ok(n == 1)
    }
    pub fn finish(
        &self,
        symbol: &str,
        attempt: i64,
        history: Option<&AnnualHistory>,
    ) -> AppResult<()> {
        let payload = history.map(serde_json::to_string).transpose()?;
        self.0.conn()?.execute(
            "UPDATE annual_snapshots SET failed=($3::text IS NULL),payload=COALESCE($3,payload),
              succeeded_at=CASE WHEN $3 IS NULL THEN succeeded_at ELSE $2 END
              WHERE symbol=$1 AND attempted_at=$2",
            params![symbol, attempt, payload],
        )?;
        Ok(())
    }
    #[cfg(test)]
    pub fn test() -> Self {
        Self::open(
            &std::env::var("MARIO_TEST_DATABASE_URL").unwrap(),
            &format!("annual_test_{}", uuid::Uuid::new_v4().simple()),
        )
        .unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::market::annuals::AnnualReport;
    #[test]
    fn shared_claims_expire_and_failed_or_late_writers_preserve_good_reports() {
        let store = PublicAnnuals::test();
        let symbol = "600900.SS";
        let keys = [String::from(symbol)];
        let history = AnnualHistory {
            source: "https://example.test/reports".into(),
            fetched_at: "2026-04-17T08:00:00Z".into(),
            reports: vec![AnnualReport {
                period: "2025-12-31".parse().unwrap(),
                disclosed_on: "2026-04-17".parse().unwrap(),
                adjusted_profit: Some("12.5".into()),
                weighted_roe: None,
            }],
        };
        assert!(store.snapshots(&keys).unwrap().is_empty());
        assert!(store.claim(symbol, 0).unwrap());
        assert!(!store.claim(symbol, 1799).unwrap());
        store.finish(symbol, 0, None).unwrap();
        let snapshots = store.snapshots(&keys).unwrap();
        assert!(snapshots[symbol].failed && snapshots[symbol].history.is_none());
        assert!(store.claim(symbol, 1800).unwrap());
        store.finish(symbol, 1800, Some(&history)).unwrap();
        assert!(!store.claim(symbol, 1800 + 86_399).unwrap());
        let day = 1800 + 86_400;
        assert!(store.claim(symbol, day).unwrap());
        store.finish(symbol, day, None).unwrap();
        let snapshots = store.snapshots(&keys).unwrap();
        assert!(snapshots[symbol].failed);
        assert_eq!(
            snapshots[symbol].history.as_ref().unwrap().reports[0]
                .adjusted_profit
                .as_deref(),
            Some("12.5")
        );
        assert!(store.claim(symbol, day + 1800).unwrap());
        assert!(store.claim(symbol, day + 3600).unwrap());
        store.finish(symbol, day + 3600, Some(&history)).unwrap();
        store.finish(symbol, day + 1800, None).unwrap();
        assert!(!store.snapshots(&keys).unwrap()[symbol].failed);
        assert!(store.snapshots(&["000333.SZ".into()]).unwrap().is_empty());
        store.0.conn().unwrap().execute(
            "INSERT INTO annual_snapshots(symbol,payload,attempted_at) VALUES ('000333.SZ','broken',0)",[],
        ).unwrap();
        let mixed = store
            .snapshots(&[symbol.into(), "000333.SZ".into()])
            .unwrap();
        assert!(mixed[symbol].history.is_some());
        assert!(mixed["000333.SZ"].failed && mixed["000333.SZ"].history.is_none());
    }
}
