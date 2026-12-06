use super::*;
use serde_json::json;
#[tokio::test(start_paused = true)]
async fn coherent_history_and_domestic_row_parsing_enforce_exact_identity() {
    let day = "2026-11-06".parse().unwrap();
    let mut history = crate::models::market::history::tests::fixture("600941.SS", day);
    history.bars.pop();
    let history = history.normalize().unwrap();
    let expected = history.revision().unwrap();
    let res = coherent_history(
        "600941.SS",
        day,
        async { Ok(history) },
        [
            std::future::pending::<AppResult<PriceHistory>>(),
            std::future::pending::<AppResult<PriceHistory>>(),
        ],
    )
    .await
    .unwrap();
    assert_eq!(res.revision().unwrap(), expected);
    let sec = crate::models::market::eastmoney::security("600941.SS", "SHH").unwrap();
    let val = json!({"rc":0,"data":{"code":"600941","market":1,"klines":["2026-11-05,1,100.24","2026-11-06,1,103.49"]}});
    let rows = parse_rows(&val, &sec, day, false).unwrap();
    assert_eq!(rows[&day].as_deref(), Some("103.49"));
    let wrong = crate::models::market::eastmoney::security("600941.SZ", "SHZ").unwrap();
    assert!(parse_rows(&val, &wrong, day, false).is_err());
    let dup = json!({"rc":0,"data":{"code":"600941","market":1,"klines":["2026-11-06,1,2","2026-11-06,1,3"]}});
    assert!(parse_rows(&dup, &sec, day, false).is_err());
}
