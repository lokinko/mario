//! Observation preferences share the account settings table and its backup transaction.
use super::{AppResult, Database};
use crate::{db::settings::user::UserSetting, storage::OptionalRow};
use crate::{models::watch::rules::WatchRules, storage::Connection};
pub(super) fn load(conn: &Connection) -> AppResult<WatchRules> {
    let payload: Option<String> = conn
        .query_row(
            "SELECT value FROM settings WHERE key=$1",
            [UserSetting::WatchRules.key()],
            |r| r.get(0),
        )
        .optional()?;
    let rules = payload
        .as_deref()
        .map(serde_json::from_str)
        .transpose()?
        .unwrap_or_default();
    WatchRules::validate(&rules)?;
    Ok(rules)
}
impl Database {
    pub fn watch_rules(&self) -> AppResult<WatchRules> {
        let conn = self.conn()?;
        load(&conn)
    }
    pub fn save_watch_rules(&self, rules: WatchRules, expected: WatchRules) -> AppResult<()> {
        rules.validate()?;
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        let current = load(&tx)?;
        reject!(
            current != expected,
            Conflict,
            "观察规则已被更新，请重新读取后核对；当前草稿已保留"
        );
        if current == rules {
            return Ok(());
        }
        tx.execute("INSERT INTO settings(key,value) VALUES ($1,$2) ON CONFLICT(key) DO UPDATE SET value=excluded.value", [UserSetting::WatchRules.key(), serde_json::to_string(&rules)?])?;
        tx.execute(
            "UPDATE watch_observations SET alert=0,read_at=NULL WHERE alert<>0",
            [],
        )?;
        tx.commit()?;
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{db::SyncValue, models::watch as wm};
    #[test]
    fn account_rules_project_current_facts_preserve_history_and_survive_restart_and_backups() {
        let account = crate::db::TestAccount::new();
        let (db, other) = (account.open(), Database::test());
        let entry = db
            .save_watch(wm::WatchInput {
                symbol: "600036.SS".into(),
                name: "测试公司".into(),
                thesis: String::new(),
            })
            .unwrap();
        let grid: wm::grid::GridPlan = serde_json::from_value(serde_json::json!({"budget":"1000","basePrice":"10","sizeUnit":"budgetPct","levels":[{"price":"9","size":"50"}]})).unwrap();
        db.set_watch_grid(&entry.input.symbol, Some(grid.clone()))
            .unwrap();
        let (data, day) = wm::tests::market_fixture();
        let orig = wm::evaluate(
            &WatchRules::default(),
            &entry.input.symbol,
            &data,
            day,
            "2026-07-03T12:00:00Z".into(),
        );
        db.save_watch_observation(&entry, Some(&orig), &orig.checked_at, day, None)
            .unwrap();
        let before = db.watch_board(day).unwrap();
        assert!(before.rows[0].alert);
        let rules = WatchRules {
            min_yield_bps: 600,
            ..WatchRules::default()
        };
        db.save_watch_rules(rules, WatchRules::default()).unwrap();
        let b = db.watch_board(day).unwrap();
        assert!(
            b.rules == rules
                && b.rows[0].latest.as_ref().unwrap().status == wm::WatchStatus::Waiting
                && !b.rows[0].alert
                && b.weekly == before.weekly
        );
        assert!(
            other.watch_rules().unwrap() == WatchRules::default()
                && other.watch_entries().unwrap().is_empty()
        );
        db.save_watch_observation(&entry, Some(&orig), &orig.checked_at, day, None)
            .unwrap();
        let b2 = db.watch_board(day).unwrap();
        assert!(b2.rows[0].latest.as_ref().unwrap().rules == rules && !b2.rows[0].alert);
        let backup = db.export_sync_data().unwrap();
        assert_eq!(
            backup.schema_version,
            crate::db::SYNC_DATASET_SCHEMA_VERSION
        );
        other.import_sync_data(&backup).unwrap();
        assert_eq!(other.watch_rules().unwrap(), rules);
        drop(db);
        assert_eq!(
            account.reopen_from_old_release().watch_rules().unwrap(),
            rules
        );
        let mut without = backup.clone();
        without
            .tables
            .iter_mut()
            .find(|t| t.name == "settings")
            .unwrap()
            .rows
            .retain(|r| r[0] != SyncValue::Text("watch.rules".into()));
        other.import_sync_data(&without).unwrap();
        assert!(
            other.watch_rules().unwrap() == WatchRules::default()
                && other.watch_entries().unwrap()[0].grid_plan == Some(grid)
        );
        let mut corrupt = backup;
        corrupt
            .tables
            .iter_mut()
            .find(|t| t.name == "settings")
            .unwrap()
            .rows
            .iter_mut()
            .find(|r| r[0] == SyncValue::Text("watch.rules".into()))
            .unwrap()[1] = SyncValue::Text("{}".into());
        assert!(
            other.import_sync_data(&corrupt).is_err()
                && other.watch_rules().unwrap() == WatchRules::default()
        );
    }
}
