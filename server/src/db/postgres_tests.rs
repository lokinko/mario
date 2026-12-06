use super::*;
st! { struct Tenant { url: String, user: String, schema: String, admin: postgres::Client } }
impl Tenant {
    fn existing() -> Self {
        let url = std::env::var("MARIO_TEST_DATABASE_URL").expect("set MARIO_TEST_DATABASE_URL");
        let id = Uuid::new_v4();
        let (user, schema) = (id.to_string(), format!("user_{}", id.simple()));
        let admin = postgres::Client::connect(&url, postgres::NoTls).unwrap();
        let mut t = Self {
            url,
            user,
            schema,
            admin,
        };
        let db = Database::postgres(&t.url, &t.user).unwrap();
        db.save_profile(&FinancialProfile {
            monthly_income: 12345.0,
            ..Default::default()
        })
        .unwrap();
        db.conn()
            .unwrap()
            .execute(
                "INSERT INTO settings(key,value) VALUES ('migration-test','keep-me')",
                [],
            )
            .unwrap();
        drop(db);
        t.sql("DROP TABLE research_attachments; ALTER TABLE data_revision DROP COLUMN schema_version;");
        t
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
    let mut t = Tenant::existing();
    let before: i64 = t
        .admin
        .query_one("SELECT revision FROM data_revision WHERE id=1", &[])
        .unwrap()
        .get(0);
    let handles: Vec<_> = (0..2).map(|_| {
        let (url, user) = (t.url.clone(), t.user.clone());
        std::thread::spawn(move || {
            let db = Database::postgres(&url, &user).unwrap();
            assert_eq!((db.snapshot().unwrap().profile.monthly_income, db.revision().unwrap()), (12345.0, before.to_string()));
            assert_eq!(db.conn().unwrap().query_row("SELECT value FROM settings WHERE key='migration-test'", [], |r| r.get::<_, String>(0)).unwrap(), "keep-me");
            db.conn().unwrap().query_all("SELECT evidence_id, id, name, byte_size, extracted_text, extraction_note FROM research_attachments ORDER BY id", [], |_| Ok(())).unwrap();
        })
    }).collect();
    for h in handles {
        h.join().unwrap();
    }
    assert!(t.check(&format!(
        "SELECT schema_version={} FROM data_revision WHERE id=1",
        schema::POSTGRES_SCHEMA_VERSION
    )));
    assert!(t.check("SELECT EXISTS (SELECT 1 FROM pg_trigger WHERE tgrelid='research_attachments'::regclass AND tgname='data_changed')"));
    t.sql("CREATE FUNCTION reject_repeat_migration() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'migration unexpectedly repeated'; END; $$; CREATE TRIGGER reject_repeat_migration BEFORE INSERT ON data_revision FOR EACH ROW EXECUTE FUNCTION reject_repeat_migration();");
    let db = Database::postgres(&t.url, &t.user).unwrap();
    assert_eq!(db.revision().unwrap(), before.to_string());
}
#[test]
fn postgres_migrations_roll_back_failed_upgrade_and_allow_retry() {
    let mut t = Tenant::existing();
    t.sql("CREATE FUNCTION reject_schema_stamp() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'test migration failure'; END; $$; CREATE TRIGGER reject_schema_stamp BEFORE UPDATE ON data_revision FOR EACH ROW EXECUTE FUNCTION reject_schema_stamp();");
    let err = Database::postgres(&t.url, &t.user)
        .err()
        .expect("upgrade must fail");
    assert!(format!("{err:?}").contains("test migration failure"));
    assert!(t.check("SELECT to_regclass('research_attachments') IS NULL"));
    assert!(!t.check("SELECT EXISTS (SELECT 1 FROM pg_attribute WHERE attrelid='data_revision'::regclass AND attname='schema_version' AND NOT attisdropped)"));
    t.sql(
        "DROP TRIGGER reject_schema_stamp ON data_revision; DROP FUNCTION reject_schema_stamp();",
    );
    let db = Database::postgres(&t.url, &t.user).unwrap();
    assert_eq!(db.snapshot().unwrap().profile.monthly_income, 12345.0);
}
#[test]
fn postgres_persists_manual_unit_prices_across_backup_and_reopen() {
    let t = Tenant::existing();
    let db = Database::postgres(&t.url, &t.user).unwrap();
    let input: HoldingInput = serde_json::from_value(serde_json::json!({
        "symbol":"IDX", "name":"手动持仓", "assetClass":"基金", "marketValue":0, "costBasis":0,
        "costPrice":1.2345, "quantity":100.5, "currentPrice":1.4567, "targetPct":0, "currency":"CNY", "valuationDate":"2026-01-01"
    })).unwrap();
    let s = db.add_holding(&input).unwrap();
    let h = &s.holdings[0];
    assert_eq!(
        (
            h.cost_price,
            h.quantity,
            h.current_price,
            h.market_value,
            h.cost_basis
        ),
        (
            Some(1.2345),
            Some(100.5),
            Some(1.4567),
            146.39835,
            124.06725
        )
    );
    assert_eq!(
        s.accounting.as_ref().unwrap().holdings[&h.id]
            .amounts
            .market_value,
        "146.39835"
    );
    let exp = db.export_sync_data().unwrap();
    db.import_sync_data(&exp).unwrap();
    drop(db);
    assert_eq!(
        Database::postgres(&t.url, &t.user)
            .unwrap()
            .snapshot()
            .unwrap()
            .holdings[0]
            .current_price,
        Some(1.4567)
    );
}
