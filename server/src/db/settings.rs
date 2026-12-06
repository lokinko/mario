//! Typed settings access. Raw string access is private to this storage primitive.
pub(super) mod ai;
pub(super) mod user;
use crate::db::Database;
use crate::storage::{params, OptionalRow};
use crate::AppResult;
use ai::AiSetting;
use user::UserSetting;
fn read(db: &Database, key: &str) -> AppResult<Option<String>> {
    Ok(db
        .conn()?
        .query_row("SELECT value FROM settings WHERE key=$1", [key], |row| {
            row.get(0)
        })
        .optional()?)
}
fn write(db: &Database, key: &str, value: &str) -> AppResult<()> {
    db.conn()?.execute("INSERT INTO settings (key,value) VALUES ($1,$2) ON CONFLICT(key) DO UPDATE SET value=excluded.value", params![key,value])?;
    Ok(())
}
fn remove(db: &Database, key: &str) -> AppResult<()> {
    db.conn()?
        .execute("DELETE FROM settings WHERE key=$1", [key])?;
    Ok(())
}
/// Shared backup coordination includes user facts and memory progress, excluding model setup.
pub(super) fn backup_predicate() -> String {
    format!(
        "key LIKE '{}%' OR key LIKE '{}%' OR key='{}' OR key='{}' OR key='{}' OR key='{}'",
        UserSetting::FX_BOOK_PREFIX,
        UserSetting::FX_QUOTE_PREFIX,
        UserSetting::Methodology.key(),
        UserSetting::WatchRules.key(),
        AiSetting::DreamState.key(),
        AiSetting::DailyReviewSettings.key()
    )
}
pub(super) fn is_backup_setting(key: &str) -> bool {
    key.starts_with(UserSetting::FX_BOOK_PREFIX)
        || key.starts_with(UserSetting::FX_QUOTE_PREFIX)
        || key == UserSetting::Methodology.key()
        || key == UserSetting::WatchRules.key()
        || key == AiSetting::DreamState.key()
        || key == AiSetting::DailyReviewSettings.key()
}
impl Database {
    pub(super) fn user_setting(&self, key: UserSetting<'_>) -> AppResult<Option<String>> {
        read(self, &key.key())
    }
    pub(super) fn set_user_setting(&self, key: UserSetting<'_>, value: &str) -> AppResult<()> {
        write(self, &key.key(), value)
    }
    pub(super) fn ai_setting(&self, key: AiSetting) -> AppResult<Option<String>> {
        read(self, key.key())
    }
    pub(super) fn set_ai_setting(&self, key: AiSetting, value: &str) -> AppResult<()> {
        write(self, key.key(), value)
    }
    pub(super) fn delete_ai_setting(&self, key: AiSetting) -> AppResult<()> {
        remove(self, key.key())
    }
    #[cfg(test)]
    pub fn set_setting(&self, key: &str, value: &str) -> AppResult<()> {
        write(self, key, value)
    }
}
