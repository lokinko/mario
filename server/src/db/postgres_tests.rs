use super::*;

struct Tenant {
    url: String,
    user: String,
    schema: String,
    admin: postgres::Client,
}

impl Tenant {
    fn existing() -> Self {
        let url = std::env::var("MARIO_TEST_DATABASE_URL")
            .expect("set MARIO_TEST_DATABASE_URL to a disposable PostgreSQL database");
        let id = Uuid::new_v4();
        let user = id.to_string();
        let schema = format!("user_{}", id.simple());
        let admin = postgres::Client::connect(&url, postgres::NoTls).unwrap();
        let mut tenant = Self {
            url,
            user,
            schema,
            admin,
        };
        let db = Database::postgres(&tenant.url, &tenant.user).unwrap();
        let profile = FinancialProfile {
            monthly_income: 12345.0,
            ..Default::default()
        };
        db.save_profile(&profile).unwrap();
        db.conn()
            .unwrap()
            .execute(
                "INSERT INTO settings(key,value) VALUES ('migration-test','keep-me')",
                [],
            )
            .unwrap();
        drop(db);
        tenant.sql(
            "DROP TABLE daily_review_items;
             ALTER TABLE data_revision DROP COLUMN schema_version;",
        );
        tenant
    }

    fn sql(&mut self, sql: &str) {
        self.admin
            .batch_execute(&format!("SET search_path TO {}; {sql}", self.schema))
            .unwrap();
    }

    fn check(&mut self, sql: &str) -> bool {
        self.admin.query_one(sql, &[]).unwrap().get(0)
    }
}

impl Drop for Tenant {
    fn drop(&mut self) {
        let _ = self
            .admin
            .batch_execute(&format!("DROP SCHEMA {} CASCADE", self.schema));
    }
}

#[test]
fn postgres_migrations_upgrade_existing_tenant_once_across_replicas() {
    let mut tenant = Tenant::existing();
    let before: i64 = tenant
        .admin
        .query_one("SELECT revision FROM data_revision WHERE id=1", &[])
        .unwrap()
        .get(0);
    let handles = (0..2)
        .map(|_| {
            let url = tenant.url.clone();
            let user = tenant.user.clone();
            std::thread::spawn(move || {
                let db = Database::postgres(&url, &user).unwrap();
                assert_eq!(db.snapshot().unwrap().profile.monthly_income, 12345.0);
                assert_eq!(db.revision().unwrap(), before.to_string());
                assert_eq!(
                    db.conn()
                        .unwrap()
                        .query_row(
                            "SELECT value FROM settings WHERE key='migration-test'",
                            [],
                            |r| r.get::<_, String>(0)
                        )
                        .unwrap(),
                    "keep-me"
                );
                db.conn()
                    .unwrap()
                    .prepare("SELECT id, run_id, review_day, kind, symbol, importance FROM daily_review_items ORDER BY id")
                    .unwrap()
                    .query_map([], |_| Ok(()))
                    .unwrap()
                    .collect::<Result<Vec<_>, _>>()
                    .unwrap();
            })
        })
        .collect::<Vec<_>>();
    for handle in handles {
        handle.join().unwrap();
    }
    assert!(tenant.check(&format!(
        "SELECT schema_version={} FROM data_revision WHERE id=1",
        schema::POSTGRES_SCHEMA_VERSION
    )));
    assert!(tenant.check("SELECT EXISTS (SELECT 1 FROM pg_trigger WHERE tgrelid='daily_review_items'::regclass AND tgname='data_changed')"));
    // Opening a current schema must skip DDL entirely.
    tenant.sql(
        "CREATE FUNCTION reject_repeat_migration() RETURNS trigger LANGUAGE plpgsql AS $$
                BEGIN RAISE EXCEPTION 'migration unexpectedly repeated'; END; $$;
                CREATE TRIGGER reject_repeat_migration BEFORE INSERT ON data_revision
                FOR EACH ROW EXECUTE FUNCTION reject_repeat_migration();",
    );
    let db = Database::postgres(&tenant.url, &tenant.user).unwrap();
    assert_eq!(db.revision().unwrap(), before.to_string());
    drop(db);
}

#[test]
fn postgres_migrations_roll_back_failed_upgrade_and_allow_retry() {
    let mut tenant = Tenant::existing();
    tenant.sql(
        "CREATE FUNCTION reject_schema_stamp() RETURNS trigger LANGUAGE plpgsql AS $$
                BEGIN RAISE EXCEPTION 'test migration failure'; END; $$;
                CREATE TRIGGER reject_schema_stamp BEFORE UPDATE ON data_revision
                FOR EACH ROW EXECUTE FUNCTION reject_schema_stamp();",
    );
    let error = Database::postgres(&tenant.url, &tenant.user)
        .err()
        .expect("upgrade must fail");
    assert!(format!("{error:?}").contains("test migration failure"));
    assert!(tenant.check("SELECT to_regclass('daily_review_items') IS NULL"));
    assert!(!tenant.check("SELECT EXISTS (SELECT 1 FROM pg_attribute WHERE attrelid='data_revision'::regclass AND attname='schema_version' AND NOT attisdropped)"));
    tenant.sql(
        "DROP TRIGGER reject_schema_stamp ON data_revision; DROP FUNCTION reject_schema_stamp();",
    );
    let db = Database::postgres(&tenant.url, &tenant.user).unwrap();
    assert_eq!(db.snapshot().unwrap().profile.monthly_income, 12345.0);
    drop(db);
}

#[test]
fn postgres_persists_manual_unit_prices_across_backup_and_reopen() {
    let tenant = Tenant::existing();
    let db = Database::postgres(&tenant.url, &tenant.user).unwrap();
    let input: HoldingInput = serde_json::from_value(serde_json::json!({
        "symbol":"IDX", "name":"手动持仓", "assetClass":"基金", "marketValue":0,
        "costBasis":0, "costPrice":1.2345, "quantity":100.5, "currentPrice":1.4567,
        "targetPct":0, "currency":"CNY", "valuationDate":"2026-01-01"
    }))
    .unwrap();
    let snapshot = db.add_holding(&input).unwrap();
    let holding = &snapshot.holdings[0];
    assert_eq!(holding.cost_price, Some(1.2345));
    assert_eq!(holding.quantity, Some(100.5));
    assert_eq!(holding.current_price, Some(1.4567));
    assert_eq!(holding.market_value, 146.39835);
    assert_eq!(
        snapshot.accounting.as_ref().unwrap().holdings[&holding.id]
            .amounts
            .market_value,
        "146.39835"
    );
    assert_eq!(holding.cost_basis, 124.06725);
    let exported = db.export_sync_data().unwrap();
    db.import_sync_data(&exported).unwrap();
    drop(db);
    assert_eq!(
        Database::postgres(&tenant.url, &tenant.user)
            .unwrap()
            .snapshot()
            .unwrap()
            .holdings[0]
            .current_price,
        Some(1.4567)
    );
}

#[test]
fn postgres_v23_to_v24_migration_drops_retired_tables_and_settings_and_preserves_retained_data() {
    let url = std::env::var("MARIO_TEST_DATABASE_URL")
        .expect("set MARIO_TEST_DATABASE_URL to a disposable PostgreSQL database");
    let id = Uuid::new_v4();
    let user = id.to_string();
    let schema_name = format!("user_{}", id.simple());
    let mut tenant = Tenant {
        url: url.clone(),
        user: user.clone(),
        schema: schema_name,
        admin: postgres::Client::connect(&url, postgres::NoTls).unwrap(),
    };
    let db = Database::postgres(&tenant.url, &tenant.user).unwrap();
    db.save_profile(&FinancialProfile {
        monthly_income: 24680.0,
        ..Default::default()
    })
    .unwrap();
    db.save_watch(crate::models::watch::WatchInput {
        symbol: "600519.SS".into(),
        name: "贵州茅台".into(),
        thesis: "长期关注".into(),
    })
    .unwrap();
    db.save_daily_review_settings(&crate::models::daily_review::DailyReviewSettings {
        enabled: true,
        schedule_time: "08:30".into(),
        scope: crate::models::daily_review::DailyReviewScope::HoldingsOnly,
        web_search: false,
    })
    .unwrap();
    drop(db);

    // Seed retired v23 tables and settings, and roll schema_version back to 23.
    tenant.sql(
        "CREATE TABLE analyses (id TEXT PRIMARY KEY, question TEXT NOT NULL, answer TEXT NOT NULL, created_at TEXT NOT NULL);
         INSERT INTO analyses VALUES ('a1', '旧问题', '旧回答', '2026-01-01T00:00:00Z');
         CREATE TABLE research_evidence (id TEXT PRIMARY KEY, claim TEXT NOT NULL);
         INSERT INTO research_evidence VALUES ('e1', '旧资料');
         CREATE TABLE research_attachments (id TEXT PRIMARY KEY, evidence_id TEXT NOT NULL REFERENCES research_evidence(id));
         INSERT INTO research_attachments VALUES ('att1', 'e1');
         CREATE TABLE analysis_memories (id TEXT PRIMARY KEY, statement TEXT NOT NULL);
         INSERT INTO analysis_memories VALUES ('m1', '旧记忆');
         INSERT INTO settings(key, value) VALUES
           ('investment.methodology', '旧方法论'),
           ('analysis.settings', '{\"workflow\":\"council\"}'),
           ('memory.dream_state', '{}')
         ON CONFLICT(key) DO UPDATE SET value = excluded.value;
         UPDATE data_revision SET schema_version = 23 WHERE id = 1;",
    );

    let upgraded = Database::postgres(&tenant.url, &tenant.user).unwrap();
    assert!(tenant.check("SELECT schema_version = 24 FROM data_revision WHERE id = 1"));
    for table in [
        "research_attachments",
        "research_evidence",
        "analyses",
        "analysis_memories",
    ] {
        assert!(
            tenant.check(&format!("SELECT to_regclass('{table}') IS NULL")),
            "retired table {table} should be dropped in v24"
        );
    }
    for key in [
        "investment.methodology",
        "analysis.settings",
        "memory.dream_state",
    ] {
        assert!(
            upgraded.setting(key).unwrap().is_none(),
            "retired setting {key} should be deleted in v24"
        );
    }
    assert_eq!(upgraded.snapshot().unwrap().profile.monthly_income, 24680.0);
    assert_eq!(upgraded.watch_entries().unwrap().len(), 1);
    assert_eq!(
        upgraded.daily_review_settings().unwrap().schedule_time,
        "08:30"
    );
}
