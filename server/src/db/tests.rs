use super::*;
fn detailed_holding_input() -> HoldingInput {
    serde_json::from_value(serde_json::json!({
        "symbol": "0700.HK", "name": "腾讯控股", "assetClass": "股票", "marketValue": 35000.0, "costBasis": 30000.0,
        "costPrice": 300.0, "quantity": 100.0, "currentPrice": 350.0, "targetPct": 40.0, "currency": "HKD",
        "fxRateToBase": 0.92, "valuationDate": "2026-01-10", "fxRateSource": "manual", "fxRateObservedOn": "2026-01-10"
    })).unwrap()
}
#[test]
fn upgrades_backups_and_private_settings_boundary() {
    let account = crate::db::TestAccount::new();
    let db = account.open();
    let holding = db.add_holding(&detailed_holding_input()).unwrap();
    db.save_profile(&FinancialProfile {
        monthly_income: 12345.0,
        ..Default::default()
    })
    .unwrap();
    db.add_research_evidence(&ResearchEvidenceInput {
        content: "待核对资料\n来源：https://example.com/source".into(),
        ..Default::default()
    })
    .unwrap();
    db.set_setting("model.api-key", "private-secret").unwrap();
    let export = db.export_sync_data().unwrap();
    assert!(!serde_json::to_string(&export)
        .unwrap()
        .contains("private-secret"));
    db.conn()
        .unwrap()
        .execute_batch("CREATE TABLE trade_settlements (trade_id TEXT PRIMARY KEY);")
        .unwrap();
    drop(db);
    let reopened = account.reopen_from_old_release();
    assert_eq!(
        reopened.snapshot().unwrap().holdings[0].id,
        holding.holdings[0].id
    );
    let retired: i64 = reopened.conn().unwrap().query_row("SELECT COUNT(*) FROM pg_tables WHERE schemaname=current_schema() AND tablename='trade_settlements'", [], |r| r.get(0)).unwrap();
    assert_eq!(retired, 0);
    let target = Database::test();
    target
        .save_profile(&FinancialProfile {
            monthly_income: 999.0,
            ..Default::default()
        })
        .unwrap();
    let mut bad = export.clone();
    bad.schema_version = SYNC_DATASET_SCHEMA_VERSION - 1;
    assert!(matches!(
        target.import_sync_data(&bad),
        Err(AppError::Validation(_))
    ));
    assert_eq!(target.snapshot().unwrap().profile.monthly_income, 999.0);
    let empty = Database::test();
    empty.import_sync_data(&export).unwrap();
    let s = empty.snapshot().unwrap();
    assert_eq!((s.profile.monthly_income, s.holdings.len()), (12345.0, 1));
}
#[test]
fn evidence_lifecycle_tags_and_manual_holding_validation() {
    let db = Database::test();
    let ev = db
        .add_research_evidence(&ResearchEvidenceInput {
            content: "财报摘录\n来源：https://example.com/q1".into(),
            asset_name: "腾讯控股".into(),
            category: "财报".into(),
            ..Default::default()
        })
        .unwrap();
    let updated = db
        .set_research_evidence_tags(
            &ev.id,
            &crate::models::research::ResearchEvidenceTagsInput {
                asset_name: "腾讯".into(),
                category: "高分红".into(),
            },
        )
        .unwrap();
    assert_eq!(updated.category, "高分红");
    db.set_research_evidence_status(&ev.id, false).unwrap();
    assert!(!db.research_evidence().unwrap()[0].active);
    assert_eq!(
        db.add_holding(&detailed_holding_input()).unwrap().holdings[0].quantity,
        Some(100.0)
    );
    let mut bad = detailed_holding_input();
    bad.quantity = Some(-1.0);
    assert!(db.add_holding(&bad).is_err());
    db.conn().unwrap().execute_batch("INSERT INTO analyses(id,question,answer,trace,created_at) VALUES ('a1','问题','答','{\"futureField\":123}','2026-01-01T00:00:00Z');").unwrap();
    assert_eq!(db.analysis_history().unwrap().len(), 1);
}
