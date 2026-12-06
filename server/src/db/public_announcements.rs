//! Public statutory announcement cache in mario_market. Shared across accounts.
use crate::storage::{params, ManagedConn, OptionalRow};
use crate::{models::market::announcements::AnnouncementSnapshot, AppResult};
pub(crate) struct PublicAnnouncements(ManagedConn);
impl PublicAnnouncements {
    pub fn postgres(url: &str) -> AppResult<Self> {
        Self::open(url, "mario_market")
    }
    fn open(url: &str, schema: &str) -> AppResult<Self> {
        Ok(Self(ManagedConn::open(
            url,
            schema,
            "SELECT pg_advisory_xact_lock(hashtextextended(current_schema(),0)); CREATE TABLE IF NOT EXISTS announcement_snapshots (symbol TEXT PRIMARY KEY, payload TEXT NOT NULL);",
        )?))
    }
    #[cfg(test)]
    pub(crate) fn test() -> Self {
        Self::open(
            &std::env::var("MARIO_TEST_DATABASE_URL").unwrap(),
            &format!("ann_test_{}", uuid::Uuid::new_v4().simple()),
        )
        .unwrap()
    }
    pub fn snapshot(&self, symbol: &str) -> AppResult<AnnouncementSnapshot> {
        let payload: Option<String> = self.0.read(|c| {
            c.query_row(
                "SELECT payload FROM announcement_snapshots WHERE symbol=$1",
                [symbol],
                |r| r.get(0),
            )
            .optional()
        })?;
        Ok(payload
            .as_deref()
            .map(serde_json::from_str)
            .transpose()?
            .unwrap_or_default())
    }
    pub fn save_snapshot(&self, symbol: &str, snapshot: &AnnouncementSnapshot) -> AppResult<()> {
        reject!(
            snapshot
                .attempted_at
                .as_ref()
                .is_none_or(|s| chrono::DateTime::parse_from_rfc3339(s).is_err())
                || snapshot
                    .fetched_at
                    .as_ref()
                    .is_some_and(|s| chrono::DateTime::parse_from_rfc3339(s).is_err())
                || snapshot.announcements.iter().any(|a| a.symbol != symbol),
            "官方公告来源或采集时间无效"
        );
        self.0.conn()?.execute(
            "INSERT INTO announcement_snapshots(symbol,payload) VALUES ($1,$2) ON CONFLICT(symbol) DO UPDATE SET payload=(CASE WHEN announcement_snapshots.payload::jsonb->>'fetchedAt' IS NOT NULL AND (excluded.payload::jsonb->>'fetchedAt' IS NULL OR (announcement_snapshots.payload::jsonb->>'fetchedAt')::timestamptz > (excluded.payload::jsonb->>'fetchedAt')::timestamptz) THEN jsonb_set(jsonb_set(excluded.payload::jsonb,'{announcements}',announcement_snapshots.payload::jsonb->'announcements'),'{fetchedAt}',announcement_snapshots.payload::jsonb->'fetchedAt') ELSE excluded.payload::jsonb END)::text WHERE (announcement_snapshots.payload::jsonb->>'attemptedAt')::timestamptz <= (excluded.payload::jsonb->>'attemptedAt')::timestamptz",
            params![symbol, serde_json::to_string(snapshot)?],
        )?;
        Ok(())
    }
}
