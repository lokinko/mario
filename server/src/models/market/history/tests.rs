use super::*;
#[test]
fn overseas_eastmoney_sources_bind_market_currency_and_the_exact_symbol() {
    let day = "2026-11-06".parse().unwrap();
    for (symbol, exchange, currency) in [
        ("0700.HK", "HKG", "HKD"),
        ("QQQ", "NASDAQ", "USD"),
        ("PDD", "NASDAQ", "USD"),
        ("VOO", "AMEX", "USD"),
        ("KO", "NYSE", "USD"),
    ] {
        let sec = super::super::eastmoney::security(symbol, exchange).unwrap();
        let mut h = fixture(symbol, day);
        let url = format!(
            "https://push2his.eastmoney.com/api/qt/stock/kline/get?secid={}&klt=101&fqt=0",
            sec.secid()
        );
        (
            h.provider_code,
            h.provider_name,
            h.exchange,
            h.currency,
            h.raw_price_basis,
        ) = (
            "eastmoney".into(),
            "东方财富".into(),
            exchange.into(),
            currency.into(),
            "unadjusted_daily_close".into(),
        );
        (h.adjusted_source_url, h.raw_source_url, h.methodology_url) = (
            url.replace("fqt=0", "fqt=1"),
            url,
            super::super::eastmoney_methodology_url(symbol),
        );
        h.validate().unwrap();
        for case in ["market", "symbol", "currency", "duplicate", "host"] {
            let mut w = h.clone();
            match case {
                "market" => w.raw_source_url = w.raw_source_url.replace(&sec.secid(), "106.PDD"),
                "symbol" => w.symbol = "AAPL".into(),
                "currency" => w.currency = "JPY".into(),
                "duplicate" => w.raw_source_url.push_str("&secid=105.QQQ"),
                _ => {
                    w.raw_source_url = w
                        .raw_source_url
                        .replace("push2his.eastmoney.com", "attacker.test")
                }
            }
            assert!(w.validate().is_err(), "{symbol}: {case}");
        }
    }
}
pub(crate) fn fixture(symbol: &str, through: NaiveDate) -> PriceHistory {
    let (data, end) = crate::models::watch::tests::market_fixture();
    let src = format!("https://query1.finance.yahoo.com/v8/finance/chart/{symbol}?interval=1d");
    let ccy = if symbol.ends_with(".SS") || symbol.ends_with(".SZ") {
        "CNY"
    } else {
        "USD"
    };
    let bars: Vec<_> = data
        .bars
        .into_iter()
        .map(|b| DailyPrice {
            day: b.day + (through - end),
            raw_close: Some("100".into()),
            adjusted_close: Some("100".into()),
        })
        .collect();
    serde_json::from_value::<PriceHistory>(serde_json::json!({
        "symbol": symbol, "currency": ccy, "windowStart": history_start(through), "completedThrough": through, "adjustmentAnchor": through,
        "fetchedAt": chrono::Utc::now().to_rfc3339(), "providerCode": "yahoo", "providerName": "Yahoo Finance", "rawPriceBasis": "split_adjusted_daily_close",
        "rawSourceUrl": src, "adjustedSourceUrl": src, "actionSourceUrls": [], "methodologyUrl": crate::models::market::METHODOLOGY_URL,
        "exchange": "TEST", "micCode": "", "instrumentType": "EQUITY", "bars": bars, "splits": []
    })).unwrap().normalize().unwrap()
}
