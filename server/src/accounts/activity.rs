//! Site usage metadata lives with account authority, never in a tenant ledger.
use super::Accounts;
use crate::storage::{params, Connection};
use crate::{AppError, AppResult};
pub(super) fn initialize(conn: &Connection) -> AppResult<()> {
    conn.execute_batch("BEGIN; CREATE TABLE IF NOT EXISTS activity_metadata(id INTEGER PRIMARY KEY CHECK(id=1), started_at BIGINT NOT NULL); INSERT INTO activity_metadata VALUES(1,EXTRACT(EPOCH FROM NOW())::BIGINT) ON CONFLICT DO NOTHING; CREATE TABLE IF NOT EXISTS activity_minutes(user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE, minute BIGINT NOT NULL, page TEXT NOT NULL, PRIMARY KEY(user_id,minute,page)); CREATE INDEX IF NOT EXISTS activity_minute_time ON activity_minutes(minute); COMMIT;")?;
    Ok(())
}
en! { #[derive(Clone, Copy, serde::Deserialize)] #[serde(rename_all = "lowercase")] pub(crate) enum Page { Watch, Facts, Evidence, Review, Advisor, Methodology, Settings, } }
impl Page {
    fn name(self) -> &'static str {
        match self {
            Self::Watch => "watch",
            Self::Facts => "facts",
            Self::Evidence => "evidence",
            Self::Review => "review",
            Self::Advisor => "advisor",
            Self::Methodology => "methodology",
            Self::Settings => "settings",
        }
    }
}
sdto! {
    pub(crate) struct UsageDashboard { generated_at: i64, days: i64, total_users: i64, daily_active: i64, weekly_active: i64, monthly_active: i64, daily: Vec<DailyUsage>, registrations: Vec<DailyRegistration>, registered_before_tracking: i64, users: Vec<UserUsage>, pages: Vec<PageUsage> }
    struct DailyRegistration { date: String, new_users: i64, total_users: i64 }
    struct DailyUsage { date: String, active_users: i64, active_minutes: i64 }
    struct UserUsage { user_id: String, email: String, last_seen: Option<i64>, active_days: i64, active_minutes: i64 }
    struct PageUsage { page: String, active_users: i64, active_minutes: i64 }
}
fn day_start(now: i64) -> i64 {
    (now + 8 * 3600).div_euclid(86400) * 86400 - 8 * 3600
}
fn shanghai_date(day_start_minute: i64) -> String {
    chrono::DateTime::from_timestamp(day_start_minute * 60 + 8 * 3600, 0)
        .unwrap()
        .format("%Y-%m-%d")
        .to_string()
}
impl Accounts {
    pub(crate) fn record_activity(&self, user: &str, page: Page) -> AppResult<()> {
        self.record_activity_at(user, page, chrono::Utc::now().timestamp())
    }
    fn record_activity_at(&self, user: &str, page: Page, now: i64) -> AppResult<()> {
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        tx.execute(
            "DELETE FROM activity_minutes WHERE minute<$1",
            [(day_start(now) - 89 * 86400) / 60],
        )?;
        tx.execute("INSERT INTO activity_minutes(user_id,minute,page) VALUES($1,$2,$3) ON CONFLICT DO NOTHING",params![user,now/60,page.name()])?;
        tx.commit()?;
        Ok(())
    }
    pub(crate) fn usage_dashboard(&self, user: &str, days: i64) -> AppResult<UsageDashboard> {
        self.usage_dashboard_at(user, days, chrono::Utc::now().timestamp())
    }
    fn usage_dashboard_at(&self, user: &str, days: i64, now: i64) -> AppResult<UsageDashboard> {
        reject!(!matches!(days, 7 | 30 | 90), "统计范围须为 7、30 或 90 天");
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        tx.execute_batch("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")?;
        let allowed: bool =
            tx.query_row("SELECT is_superuser FROM users WHERE id=$1", [user], |r| {
                r.get(0)
            })?;
        if !allowed {
            return Err(AppError::Forbidden("仅超级账户可查看全站活跃度".into()));
        }
        let today = day_start(now) / 60;
        let start = today - (days - 1) * 1440;
        let summary = tx.query_row("SELECT COUNT(DISTINCT user_id) FILTER(WHERE minute >= $1), COUNT(DISTINCT user_id) FILTER(WHERE minute >= $2), COUNT(DISTINCT user_id) FILTER(WHERE minute >= $3) FROM activity_minutes WHERE minute <= $4",params![today,today-6*1440,today-29*1440,now/60],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
        let rows = tx.query_all(
            "SELECT ((minute+480)/1440)*1440-480 AS day, COUNT(DISTINCT user_id), COUNT(DISTINCT (user_id,minute)) FROM activity_minutes WHERE minute >= $1 AND minute <= $2 GROUP BY day ORDER BY day DESC",
            params![start, now / 60],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?)),
        )?;
        let daily = (0..days)
            .map(|offset| {
                let minute = today - offset * 1440;
                let (_, active_users, active_minutes) = rows
                    .iter()
                    .find(|r| r.0 == minute)
                    .copied()
                    .unwrap_or((minute, 0, 0));
                DailyUsage {
                    date: shanghai_date(minute),
                    active_users,
                    active_minutes,
                }
            })
            .collect();
        let registered_before_tracking: i64 = tx.query_row(
            "SELECT COUNT(*) FROM users WHERE created_at IS NULL",
            [],
            |r| r.get(0),
        )?;
        let registered_before_range: i64 = tx.query_row(
            "SELECT COUNT(*) FROM users WHERE created_at < $1",
            [start * 60],
            |r| r.get(0),
        )?;
        let joined = tx.query_all(
            "SELECT ((created_at/60+480)/1440)*1440-480 AS day, COUNT(*) FROM users WHERE created_at >= $1 AND created_at <= $2 GROUP BY day",
            params![start * 60, now],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
        )?;
        let mut total = registered_before_tracking + registered_before_range;
        let mut registrations: Vec<_> = (0..days)
            .rev()
            .map(|offset| {
                let minute = today - offset * 1440;
                let new_users = joined.iter().find(|r| r.0 == minute).map_or(0, |r| r.1);
                total += new_users;
                DailyRegistration {
                    date: shanghai_date(minute),
                    new_users,
                    total_users: total,
                }
            })
            .collect();
        registrations.reverse();
        let users = tx.query_all(
            "SELECT u.id,u.email,MAX(a.minute)*60,COUNT(DISTINCT ((a.minute+480)/1440)),COUNT(DISTINCT a.minute) FROM users u LEFT JOIN activity_minutes a ON a.user_id=u.id AND a.minute >= $1 AND a.minute <= $2 GROUP BY u.id,u.email ORDER BY MAX(a.minute) DESC NULLS LAST,u.email",
            params![start, now / 60],
            |r| Ok(UserUsage { user_id: r.get(0)?, email: r.get(1)?, last_seen: r.get(2)?, active_days: r.get(3)?, active_minutes: r.get(4)? }),
        )?;
        let total_users = users.len() as i64;
        let pages = tx.query_all(
            "SELECT page,COUNT(DISTINCT user_id),COUNT(*) FROM activity_minutes WHERE minute >= $1 AND minute <= $2 GROUP BY page ORDER BY COUNT(*) DESC,page",
            params![start, now / 60],
            |r| Ok(PageUsage { page: r.get(0)?, active_users: r.get(1)?, active_minutes: r.get(2)? }),
        )?;
        tx.commit()?;
        Ok(UsageDashboard {
            generated_at: now,
            days,
            total_users,
            daily_active: summary.0,
            weekly_active: summary.1,
            monthly_active: summary.2,
            daily,
            registrations,
            registered_before_tracking,
            users,
            pages,
        })
    }
}
