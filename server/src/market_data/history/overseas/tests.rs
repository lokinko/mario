use super::*;
use serde_json::json;
fn us(s: &str, ex: &str, m: u16, i: &str) -> Value {
    json!({"Code":s,"Classify":"UsStock","JYS":ex,"MktNum":m.to_string(),"QuoteID":format!("{m}.{s}"),"TypeUS":i})
}
fn run(rows: Value, sym: &str) -> R<Resolved> {
    resolve(
        &json!({"QuotationCodeTable":{"Data":rows}}),
        sym,
        String::new(),
    )
}
#[test]
fn lookup_uses_exact_market_identity_and_never_the_first_fuzzy_result() {
    let r = run(
        json!([
            us("QQQI", "NASDAQ", 105, "5"),
            us("QQQ", "NASDAQ", 105, "5")
        ]),
        "QQQ",
    )
    .unwrap();
    assert_eq!(
        (r.identity.secid(), r.instrument_type),
        ("105.QQQ".into(), "ETF")
    );
    let hk = json!({"Code":"00700","Classify":"HK","JYS":"HK","MktNum":"116","QuoteID":"116.00700","TypeUS":"3","SecurityType":"19"});
    assert_eq!(
        run(json!([hk.clone()]), "0700.HK")
            .unwrap()
            .identity
            .currency,
        "HKD"
    );
    for rows in [
        json!([us("QQQI", "NASDAQ", 105, "5")]),
        json!([us("QQQ", "NASDAQ", 106, "5")]),
        json!([us("QQQ", "NASDAQ", 105, "5"), us("QQQ", "NASDAQ", 105, "5")]),
        json!([us("QQQ", "LSE", 105, "5")]),
    ] {
        assert!(run(rows, "QQQ").is_err());
    }
    for sym in ["80700.HK", "9096.HK", "BRK-B", "VOD.L", "EURUSD=X"] {
        assert!(run(json!([hk.clone()]), sym).is_err());
    }
    assert_eq!(
        run(json!([us("KO", "NYSE", 106, "1")]), "KO")
            .unwrap()
            .identity
            .secid(),
        "106.KO"
    );
    assert_eq!(
        run(json!([us("VOO", "AMEX", 107, "5")]), "VOO")
            .unwrap()
            .action_code(),
        "VOO.A"
    );
}
