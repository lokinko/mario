use super::*;
use chrono::NaiveDate;

#[test]
fn upgrades_remove_retired_tables_without_changing_active_records() {
    let account = crate::db::TestAccount::new();
    let db = account.open();
    let holding = db.add_holding(&detailed_holding_input()).unwrap();
    let before = db.export_sync_data().unwrap();
    db.conn()
        .unwrap()
        .execute_batch(
            "CREATE TABLE trade_settlements (trade_id TEXT PRIMARY KEY, settlement_mode TEXT);",
        )
        .unwrap();
    drop(db);
    for _ in 0..2 {
        let reopened = account.reopen_from_old_release();
        assert_eq!(reopened.export_sync_data().unwrap().tables, before.tables);
        assert_eq!(
            reopened.snapshot().unwrap().holdings[0].id,
            holding.holdings[0].id
        );
        let count: i64 = reopened
            .conn()
            .unwrap()
            .query_row(
                "SELECT COUNT(*) FROM pg_tables WHERE schemaname=current_schema() AND tablename='trade_settlements'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 0);
    }
}

#[test]
fn outdated_backup_versions_are_rejected_without_mutation() {
    let source = Database::test();
    source
        .save_profile(&FinancialProfile {
            monthly_income: 4567.0,
            ..Default::default()
        })
        .unwrap();
    let current = source.export_sync_data().unwrap();
    let target = Database::test();
    target
        .save_profile(&FinancialProfile {
            monthly_income: 999.0,
            ..Default::default()
        })
        .unwrap();
    for version in [
        1,
        15,
        SYNC_DATASET_SCHEMA_VERSION - 1,
        SYNC_DATASET_SCHEMA_VERSION + 1,
    ] {
        let mut mismatch = current.clone();
        mismatch.schema_version = version;
        assert!(matches!(
            target.import_sync_data(&mismatch),
            Err(AppError::Validation(_))
        ));
    }
    assert_eq!(target.snapshot().unwrap().profile.monthly_income, 999.0);
}

#[test]
fn current_backup_round_trip_preserves_data_and_excludes_private_settings() {
    let source = Database::test();
    source
        .save_profile(&FinancialProfile {
            monthly_income: 12345.0,
            ..Default::default()
        })
        .unwrap();
    source.add_holding(&detailed_holding_input()).unwrap();
    source
        .save_daily_review_settings(&crate::models::daily_review::DailyReviewSettings {
            enabled: true,
            schedule_time: "08:00".into(),
            scope: crate::models::daily_review::DailyReviewScope::HoldingsOnly,
            web_search: false,
        })
        .unwrap();
    source
        .set_setting("private-setting", "private-value")
        .unwrap();
    source
        .set_setting("model.api-key", "private-secret")
        .unwrap();
    let exported = source.export_sync_data().unwrap();
    let serialized = serde_json::to_string(&exported).unwrap();
    assert!(!serialized.contains("private-value"));
    assert!(!serialized.contains("private-secret"));
    let target = Database::test();
    target.import_sync_data(&exported).unwrap();
    assert_eq!(target.export_sync_data().unwrap().tables, exported.tables);
    assert_eq!(
        target.daily_review_settings().unwrap().schedule_time,
        "08:00"
    );
}

fn verified_quote() -> SecurityPriceQuote {
    SecurityPriceQuote {
        exact_close: None,
        splits: Vec::new(),
        symbol: "AAPL".into(),
        currency: "USD".into(),
        close: 101.25,
        requested_on: "2026-09-05".into(),
        observed_on: "2026-09-04".into(),
        staleness_days: 1,
        provider_code: "twelve_data_raw_close".into(),
        provider_name: "Twelve Data".into(),
        exchange: "NASDAQ".into(),
        mic_code: "XNAS".into(),
        instrument_type: "Common Stock".into(),
        price_basis: "unadjusted_daily_close".into(),
        source_url: "https://api.twelvedata.com/time_series?symbol=AAPL&interval=1day".into(),
        methodology_url: "https://twelvedata.com/docs/market-data/time-series".into(),
        disclaimer: "测试用的明确限制".into(),
    }
}

#[test]
fn persists_profile_and_holding() {
    let db = Database::test();
    let profile = FinancialProfile {
        monthly_expense: 10_000.0,
        emergency_fund: 60_000.0,
        ..Default::default()
    };
    db.save_profile(&profile).unwrap();
    db.add_holding(&HoldingInput {
        exact_values: None,
        cash_amount: None,
        symbol: "IDX".into(),
        name: "指数".into(),
        asset_class: "基金".into(),
        market_value: 100_000.0,
        cost_basis: 90_000.0,
        cost_price: None,
        quantity: None,
        current_price: None,
        target_pct: 100.0,
        currency: "CNY".into(),
        fx_rate_to_base: None,
        valuation_date: "2026-01-01".into(),
        fx_rate_source: String::new(),
        fx_rate_observed_on: String::new(),
    })
    .unwrap();
    let snapshot = db.snapshot().unwrap();
    assert_eq!(snapshot.holdings.len(), 1);
    assert_eq!(snapshot.emergency_months, 6.0);
}

#[test]
fn freezes_verified_holding_valuation_and_invalidates_it_on_manual_change() {
    let db = Database::test();
    db.save_profile(&FinancialProfile {
        base_currency: "USD".into(),
        ..Default::default()
    })
    .unwrap();
    let created = db
        .add_holding(&HoldingInput {
            exact_values: None,
            cash_amount: None,
            symbol: "AAPL".into(),
            name: "Apple".into(),
            asset_class: "股票".into(),
            market_value: 900.0,
            cost_basis: 800.0,
            cost_price: None,
            quantity: None,
            current_price: None,
            target_pct: 100.0,
            currency: "USD".into(),
            fx_rate_to_base: None,
            valuation_date: "2026-09-05".into(),
            fx_rate_source: String::new(),
            fx_rate_observed_on: String::new(),
        })
        .unwrap();
    let holding_id = created.holdings[0].id.clone();
    let valued = db
        .apply_verified_holding_valuation(&holding_id, 10.0, &verified_quote())
        .unwrap();
    assert_eq!(valued.holdings[0].market_value, 1_012.5);
    assert_eq!(
        db.daily_history(&crate::models::daily::HistoryQuery::default())
            .unwrap()
            .records[0]
            .total_assets,
        Some(1_012.5)
    );
    assert_eq!(valued.holding_valuations.len(), 1);
    assert_eq!(valued.holding_valuations[0].quantity, 10.0);
    assert_eq!(valued.holding_valuations[0].observed_on, "2026-09-04");

    let unchanged = HoldingInput {
        exact_values: None,
        cash_amount: None,
        symbol: "AAPL".into(),
        name: "Apple Inc.".into(),
        asset_class: "股票".into(),
        market_value: 1_012.5,
        cost_basis: 810.0,
        cost_price: None,
        quantity: Some(10.0),
        current_price: Some(101.25),
        target_pct: 100.0,
        currency: "USD".into(),
        fx_rate_to_base: None,
        valuation_date: "2026-09-05".into(),
        fx_rate_source: String::new(),
        fx_rate_observed_on: String::new(),
    };
    assert_eq!(
        db.update_holding(&holding_id, &unchanged)
            .unwrap()
            .holding_valuations
            .len(),
        1
    );
    let changed = HoldingInput {
        exact_values: None,
        cash_amount: None,
        current_price: Some(102.0),
        ..unchanged
    };
    assert!(db
        .update_holding(&holding_id, &changed)
        .unwrap()
        .holding_valuations
        .is_empty());
}

#[test]
fn rejects_verified_price_when_provider_currency_differs_from_holding() {
    let db = Database::test();
    let created = db
        .add_holding(&HoldingInput {
            exact_values: None,
            cash_amount: None,
            symbol: "AAPL".into(),
            name: "错误币种".into(),
            asset_class: "股票".into(),
            market_value: 1_000.0,
            cost_basis: 900.0,
            cost_price: None,
            quantity: None,
            current_price: None,
            target_pct: 100.0,
            currency: "CNY".into(),
            fx_rate_to_base: None,
            valuation_date: "2026-09-05".into(),
            fx_rate_source: String::new(),
            fx_rate_observed_on: String::new(),
        })
        .unwrap();
    assert!(matches!(
        db.apply_verified_holding_valuation(&created.holdings[0].id, 10.0, &verified_quote()),
        Err(AppError::Validation(_))
    ));
}

#[test]
fn trade_managed_codes_can_be_corrected_cleared_and_filled_without_changing_trades() {
    let account = crate::db::TestAccount::new();
    let db = account.open();
    db.save_profile(&FinancialProfile {
        base_currency: "USD".into(),
        ..Default::default()
    })
    .unwrap();
    let trade: crate::models::portfolio::HoldingTradeInput = serde_json::from_value(serde_json::json!({
        "requestId": Uuid::new_v4().to_string(),
        "newHolding": {
            "symbol": "AAPL", "name": "Apple", "assetClass": "股票",
            "currency": "USD"
        },
        "kind": "buy", "occurredOn": "2026-09-05",
        "sequence": 1, "quantity": "10", "price": "100", "grossAmount": "1000", "fees": "2", "taxes": "0", "account": "券商"
    }))
    .unwrap();
    super::cash::fund(&db, "USD");
    let created = db.save_holding_trade(&trade).unwrap();
    let id = &created.holdings[0].id;
    let valued = db
        .apply_verified_holding_valuation(id, 10.0, &verified_quote())
        .unwrap();
    assert_eq!(valued.holding_valuations.len(), 1);
    let mut edit: HoldingInput =
        serde_json::from_value(serde_json::to_value(&valued.holdings[0]).unwrap()).unwrap();
    for symbol in [" NEW ", "", " AAPL "] {
        edit.symbol = symbol.into();
        let updated = db.update_holding(id, &edit).unwrap();
        assert_eq!(updated.holdings[0].symbol, symbol.trim());
        assert_eq!(updated.holdings[0].quantity, valued.holdings[0].quantity);
        assert_eq!(
            updated.holdings[0].cost_price,
            valued.holdings[0].cost_price
        );
        assert_eq!(
            updated.holdings[0].cost_basis,
            valued.holdings[0].cost_basis
        );
        assert_eq!(
            updated.holdings[0].market_value,
            valued.holdings[0].market_value
        );
        assert_eq!(updated.holding_trades, valued.holding_trades);
        assert!(updated.holding_valuations.is_empty());
        if symbol.trim() != "AAPL" {
            assert!(db
                .apply_verified_holding_valuation(id, 10.0, &verified_quote())
                .is_err());
            assert_eq!(db.snapshot().unwrap().holdings[0].symbol, symbol.trim());
        }
    }
    assert_eq!(
        db.apply_verified_holding_valuation(id, 10.0, &verified_quote())
            .unwrap()
            .holding_valuations
            .len(),
        1
    );
    drop(db);
    let reopened = account.open().snapshot().unwrap();
    assert_eq!(reopened.holdings[0].symbol, "AAPL");
    assert_eq!(reopened.holding_trades, valued.holding_trades);
}

#[test]
fn sync_snapshot_rejects_unknown_or_incomplete_schema() {
    let db = Database::test();
    let mut dataset = db.export_sync_data().unwrap();
    dataset.tables.pop();
    assert!(matches!(dataset.validate(), Err(AppError::Validation(_))));
}

#[test]
fn updates_and_deletes_holding() {
    let db = Database::test();
    let input = HoldingInput {
        exact_values: None,
        cash_amount: None,
        symbol: "IDX".into(),
        name: "指数".into(),
        asset_class: "基金".into(),
        market_value: 100_000.0,
        cost_basis: 90_000.0,
        cost_price: None,
        quantity: None,
        current_price: None,
        target_pct: 100.0,
        currency: "CNY".into(),
        fx_rate_to_base: None,
        valuation_date: "2026-01-01".into(),
        fx_rate_source: String::new(),
        fx_rate_observed_on: String::new(),
    };
    let created = db.add_holding(&input).unwrap();
    let id = &created.holdings[0].id;
    let mut updated = input;
    updated.market_value = 120_000.0;
    let snapshot = db.update_holding(id, &updated).unwrap();
    assert_eq!(snapshot.holdings[0].market_value, 120_000.0);
    assert!(db
        .delete_holding(id, &Default::default())
        .unwrap()
        .holdings
        .is_empty());
}

#[test]
fn foreign_currency_is_normalized_and_base_changes_invalidate_old_rates() {
    let db = Database::test();
    let mut profile = FinancialProfile {
        base_currency: "CNY".into(),
        ..Default::default()
    };
    db.save_profile(&profile).unwrap();

    let incomplete = db
        .add_holding(&HoldingInput {
            exact_values: None,
            cash_amount: None,
            symbol: "USD".into(),
            name: "美元资产".into(),
            asset_class: "股票".into(),
            market_value: 100.0,
            cost_basis: 90.0,
            cost_price: None,
            quantity: None,
            current_price: None,
            target_pct: 70.0,
            currency: "USD".into(),
            fx_rate_to_base: None,
            valuation_date: "2026-08-31".into(),
            fx_rate_source: String::new(),
            fx_rate_observed_on: String::new(),
        })
        .unwrap();
    assert!(!incomplete.valuation_status.comparable);
    db.delete_holding(&incomplete.holdings[0].id, &Default::default())
        .unwrap();
    let usd_snapshot = db
        .add_holding(&HoldingInput {
            exact_values: None,
            cash_amount: None,
            symbol: "USD".into(),
            name: "美元资产".into(),
            asset_class: "股票".into(),
            market_value: 100.0,
            cost_basis: 90.0,
            cost_price: None,
            quantity: None,
            current_price: None,
            target_pct: 70.0,
            currency: "USD".into(),
            fx_rate_to_base: Some(7.0),
            valuation_date: "2026-08-31".into(),
            fx_rate_source: String::new(),
            fx_rate_observed_on: String::new(),
        })
        .unwrap();
    assert_eq!(usd_snapshot.holdings[0].fx_rate_source, "user_declared");
    assert_eq!(usd_snapshot.holdings[0].fx_rate_observed_on, "2026-08-31");
    let usd_id = usd_snapshot.holdings[0].id.clone();
    let snapshot = db
        .add_holding(&HoldingInput {
            exact_values: None,
            cash_amount: None,
            symbol: "CASH".into(),
            name: "人民币现金".into(),
            asset_class: "现金".into(),
            market_value: 300.0,
            cost_basis: 300.0,
            cost_price: None,
            quantity: None,
            current_price: None,
            target_pct: 30.0,
            currency: "CNY".into(),
            fx_rate_to_base: None,
            valuation_date: "2026-08-31".into(),
            fx_rate_source: String::new(),
            fx_rate_observed_on: String::new(),
        })
        .unwrap();
    let cny_id = snapshot
        .holdings
        .iter()
        .find(|holding| holding.currency == "CNY")
        .unwrap()
        .id
        .clone();
    assert_eq!(snapshot.total_value, 1_000.0);
    assert_eq!(snapshot.concentration_pct, 70.0);
    assert!(snapshot.valuation_status.comparable);
    assert_eq!(
        snapshot.valuation_status.aligned_valuation_date.as_deref(),
        Some("2026-08-31")
    );

    db.update_holding(
        &usd_id,
        &HoldingInput {
            exact_values: None,
            cash_amount: None,
            symbol: "USD".into(),
            name: "美元资产".into(),
            asset_class: "股票".into(),
            market_value: 100.0,
            cost_basis: 90.0,
            cost_price: None,
            quantity: None,
            current_price: None,
            target_pct: 70.0,
            currency: "USD".into(),
            fx_rate_to_base: Some(7.0),
            valuation_date: "2026-09-01".into(),
            fx_rate_source: String::new(),
            fx_rate_observed_on: String::new(),
        },
    )
    .unwrap();

    profile.base_currency = "USD".into();
    let changed = db.save_profile(&profile).unwrap();
    assert!(!changed.valuation_status.comparable);
    assert_eq!(changed.total_value, 0.0);
    assert_eq!(
        changed.valuation_status.missing_fx_holdings,
        vec!["人民币现金"]
    );
    let usd_after_base_change = changed
        .holdings
        .iter()
        .find(|holding| holding.id == usd_id)
        .unwrap();
    assert_eq!(usd_after_base_change.fx_rate_to_base, None);
    assert!(usd_after_base_change.fx_rate_source.is_empty());
    assert!(usd_after_base_change.fx_rate_observed_on.is_empty());
    let normalized = db
        .update_holding(
            &cny_id,
            &HoldingInput {
                exact_values: None,
                cash_amount: None,
                symbol: "CASH".into(),
                name: "人民币现金".into(),
                asset_class: "现金".into(),
                market_value: 300.0,
                cost_basis: 300.0,
                cost_price: None,
                quantity: None,
                current_price: None,
                target_pct: 30.0,
                currency: "CNY".into(),
                fx_rate_to_base: Some(0.14),
                valuation_date: "2026-09-01".into(),
                fx_rate_source: String::new(),
                fx_rate_observed_on: String::new(),
            },
        )
        .unwrap();
    assert_eq!(normalized.total_value, 142.0);
}

fn detailed_holding_input() -> HoldingInput {
    HoldingInput {
        exact_values: None,
        cash_amount: None,
        symbol: "IDX".into(),
        name: "手动持仓".into(),
        asset_class: "基金".into(),
        market_value: 999.0,
        cost_basis: 999.0,
        cost_price: Some(8.0),
        quantity: Some(100.5),
        current_price: Some(10.0),
        target_pct: 0.0,
        currency: "CNY".into(),
        fx_rate_to_base: None,
        valuation_date: "2026-01-01".into(),
        fx_rate_source: String::new(),
        fx_rate_observed_on: String::new(),
    }
}

#[test]
fn old_cash_and_security_dates_do_not_block_rebalancing() {
    let db = Database::test();
    let today = NaiveDate::parse_from_str(&crate::models::market::today(), "%Y-%m-%d").unwrap();
    let mut investment = detailed_holding_input();
    investment.valuation_date = today.to_string();
    investment.target_pct = 100.0;
    let created = db.add_holding(&investment).unwrap();
    let investment_id = created.holdings[0].id.clone();
    db.add_holding(&HoldingInput {
        symbol: String::new(),
        name: "人民币存款".into(),
        asset_class: "现金".into(),
        market_value: 10_000.0,
        cost_basis: 0.0,
        cost_price: None,
        quantity: None,
        current_price: None,
        valuation_date: (today - chrono::Duration::days(30)).to_string(),
        ..detailed_holding_input()
    })
    .unwrap();

    let snapshot = db.snapshot().unwrap();
    assert_eq!(snapshot.valuation_status.valuation_dates.len(), 2);
    assert!(snapshot.valuation_status.aligned_valuation_date.is_none());
    assert!(snapshot.valuation_status.issues.is_empty());
    assert!(!snapshot.plan.rebalancing.is_empty());
    assert!(!snapshot
        .findings
        .iter()
        .any(|finding| finding.title.contains("估值日期")));

    investment.valuation_date = (today - chrono::Duration::days(8)).to_string();
    let stale = db.update_holding(&investment_id, &investment).unwrap();
    assert!(stale.valuation_status.issues.is_empty());
    assert!(!stale.plan.rebalancing.is_empty());
    assert_eq!(
        stale.plan.as_of.as_deref(),
        Some((today - chrono::Duration::days(30)).to_string().as_str())
    );
}

#[test]
fn manual_holding_details_survive_restart_history_and_sync() {
    let account = crate::db::TestAccount::new();
    let db = account.open();
    let created = db.add_holding(&detailed_holding_input()).unwrap();
    let holding = &created.holdings[0];
    assert_eq!(holding.market_value, 1005.0);
    assert_eq!(holding.cost_basis, 804.0);
    let id = holding.id.clone();
    let mut input = detailed_holding_input();
    input.current_price = Some(12.0);
    let updated = db.update_holding(&id, &input).unwrap();
    assert_eq!(updated.holdings[0].market_value, 1206.0);
    let history = db
        .daily_history(&crate::models::daily::HistoryQuery::default())
        .unwrap();
    assert_eq!(
        history.records[0].assets[0].holding.current_price,
        Some(12.0)
    );
    let export = db.export_sync_data().unwrap();
    let copy = Database::test();
    copy.import_sync_data(&export).unwrap();
    assert_eq!(copy.snapshot().unwrap().holdings[0].quantity, Some(100.5));
    drop(db);
    let db = account.open();
    let persisted = &db.snapshot().unwrap().holdings[0];
    assert_eq!(persisted.cost_price, Some(8.0));
    assert_eq!(persisted.current_price, Some(12.0));
}

#[test]
fn manual_holding_details_reject_invalid_values_and_inconsistent_sync() {
    let db = Database::test();
    for (quantity, price) in [
        (None, Some(10.0)),
        (Some(10.0), None),
        (Some(-1.0), Some(10.0)),
        (Some(1e15), Some(10.0)),
        (Some(1.0), Some(f64::INFINITY)),
    ] {
        let mut input = detailed_holding_input();
        input.quantity = quantity;
        input.current_price = price;
        assert!(db.add_holding(&input).is_err());
    }
    let mut zero = detailed_holding_input();
    zero.quantity = Some(0.0);
    zero.current_price = Some(0.0);
    assert_eq!(db.add_holding(&zero).unwrap().holdings[0].market_value, 0.0);
    let mut dataset = db.export_sync_data().unwrap();
    let table = dataset
        .tables
        .iter_mut()
        .find(|t| t.name == "holdings")
        .unwrap();
    table.rows[0][16] = SyncValue::Real(-1.0);
    assert!(db.import_sync_data(&dataset).is_err());
    assert_eq!(db.snapshot().unwrap().holdings[0].current_price, Some(0.0));
}

#[test]
fn manual_total_updates_keep_unit_prices_consistent_and_reject_impossible_quantities() {
    let db = Database::test();
    let created = db.add_holding(&detailed_holding_input()).unwrap();
    let id = &created.holdings[0].id;
    let updated = db
        .update_holding_amount(
            id,
            &crate::models::daily::AmountInput {
                amount: 2010.0.to_string(),
                expected_revision: created.holding_revisions[id].clone(),
                request_id: "price-update".into(),
            },
        )
        .unwrap();
    assert_eq!(updated.holdings[0].current_price, Some(20.0));
    assert_eq!(updated.holdings[0].cost_basis, 804.0);
    let mut input = detailed_holding_input();
    input.quantity = Some(1e-10);
    let tiny = db.update_holding(id, &input).unwrap();
    assert!(db
        .update_holding_amount(
            id,
            &crate::models::daily::AmountInput {
                amount: 1e15.to_string(),
                expected_revision: tiny.holding_revisions[id].clone(),
                request_id: "oversized-unit-price".into(),
            }
        )
        .is_err());
    input.quantity = Some(0.0);
    let zero = db.update_holding(id, &input).unwrap();
    let saved_zero = db
        .update_holding_amount(
            id,
            &crate::models::daily::AmountInput {
                amount: 0.0.to_string(),
                expected_revision: zero.holding_revisions[id].clone(),
                request_id: "zero-quantity".into(),
            },
        )
        .unwrap();
    assert_eq!(saved_zero.holdings[0].current_price, Some(10.0));
    assert!(db
        .update_holding_amount(
            id,
            &crate::models::daily::AmountInput {
                amount: 1.0.to_string(),
                expected_revision: saved_zero.holding_revisions[id].clone(),
                request_id: "impossible-total".into(),
            }
        )
        .is_err());
}

#[test]
fn incomplete_target_weights_only_block_rebalancing() {
    let db = Database::test();
    let mut input = detailed_holding_input();
    input.target_pct = 99.0;
    let s = db.add_holding(&input).unwrap();
    assert!(s.valuation_status.issues.is_empty());
    assert!(s.valuation_status.comparable);
    assert!(s.total_value > 0.0);
    assert_eq!(s.plan.target_total_pct, 99.0);
    assert_eq!(
        s.plan.rebalancing_blocked_by,
        vec![crate::models::portfolio::IssueCode::InvalidTargetWeights]
    );
    assert!(s.plan.rebalancing.is_empty());
}
