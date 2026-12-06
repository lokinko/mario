use super::*;
use crate::models::{daily::AmountInput, portfolio as pm};
use serde_json::json;
fn buy(symbol: &str, date: &str) -> pm::HoldingTradeInput {
    serde_json::from_value(json!({
        "requestId": Uuid::new_v4().to_string(),
        "newHolding": {"name": symbol, "symbol": symbol, "assetClass": "股票", "currency": "CNY"},
        "kind": "buy", "occurredOn": date, "sequence": 1,
        "quantity": "10", "price": "10", "grossAmount": "100", "fees": "0", "taxes": "0", "account": "测试券商"
    })).unwrap()
}
fn funded() -> Database {
    let db = Database::test();
    cash::fund(&db, "CNY");
    db
}
#[test]
fn deletion_receipts_and_decimal_precision_round_trip() {
    let db = funded();
    let s0 = db.snapshot().unwrap();
    let cid = &s0
        .holdings
        .iter()
        .find(|h| h.asset_class == "现金")
        .unwrap()
        .id;
    let _ = db
        .update_holding_amount(
            cid,
            &AmountInput {
                amount: "999999999999999.99".into(),
                request_id: Uuid::new_v4().to_string(),
                expected_revision: s0.holding_revisions[cid].clone(),
            },
        )
        .unwrap();
    let first = buy("REMOVE", "2026-01-01");
    let s = db.save_holding_trade(&first).unwrap();
    assert_eq!(
        db.replay_financial_request(
            "POST",
            "/api/holding-trades",
            &serde_json::to_value(&first).unwrap()
        )
        .unwrap()
        .unwrap()
        .holding_trades
        .len(),
        1
    );
    let id = s.holding_trades[0].holding_id.clone();
    let mut sell = buy("", "2026-01-02");
    (
        sell.new_holding,
        sell.holding_id,
        sell.expected_revision,
        sell.kind,
        sell.price,
        sell.gross_amount,
    ) = (
        None,
        id.clone(),
        Some(s.holding_revisions[&id].clone()),
        pm::TradeKind::Sell,
        "12".into(),
        "120".into(),
    );
    let s = db.save_holding_trade(&sell).unwrap();
    assert!(db
        .delete_holding(
            &id,
            &pm::HoldingDeleteInput {
                expected_revision: "stale".into()
            }
        )
        .is_err());
    let s = db
        .delete_holding(
            &id,
            &pm::HoldingDeleteInput {
                expected_revision: s.holding_revisions[&id].clone(),
            },
        )
        .unwrap();
    assert!(s.holding_trades.is_empty() && s.cash_balances[0].amount == "999999999999999.99");
    let restored = Database::test();
    restored
        .import_sync_data(&db.export_sync_data().unwrap())
        .unwrap();
    assert_eq!(
        restored.snapshot().unwrap().cash_balances[0].amount,
        "999999999999999.99"
    );
}
#[test]
fn corporate_split_review_and_retraction_preserve_cash() {
    let db = funded();
    let s = db.save_holding_trade(&buy("SPLIT", "2026-01-01")).unwrap();
    let id = s.holding_trades[0].holding_id.clone();
    let decl: pm::ManualCorporateActionInput = serde_json::from_value(json!({
        "requestId": Uuid::new_v4().to_string(), "expectedRevision": s.holding_revisions[&id],
        "split": {"effectiveOn": "2026-01-10", "numerator": "2", "denominator": "1"}, "reason": "券商拆股通知"
    })).unwrap();
    let s = db.declare_corporate_action(&id, &decl).unwrap();
    let aid = s.corporate_actions[0].id.clone();
    let rev = |sn: &Snapshot, r: &str| pm::ConfirmCorporateActionInput {
        expected_revision: sn.holding_revisions[&id].clone(),
        reason: r.into(),
    };
    let s = db.confirm_corporate_action(&aid, &rev(&s, "确认")).unwrap();
    assert_eq!(
        (
            s.holding_trade_summaries[&id].quantity.as_str(),
            s.holding_trade_summaries[&id].cost_basis.as_str()
        ),
        ("20", "100")
    );
    let s = db
        .review_corporate_action(&aid, &rev(&s, "撤销"), "revert")
        .unwrap();
    assert_eq!(s.holding_trade_summaries[&id].quantity, "10");
}
