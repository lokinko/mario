//! One security per request. Bulk code filters are unreliable at this source.
use crate::models::market::{
    annuals::{AnnualHistory, AnnualReport},
    is_a_share_stock,
};
use crate::ports::market::AnnualProvider;
use crate::{AppError, AppResult};
use chrono::{Datelike, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde_json::Value;
use std::{collections::BTreeSet, time::Duration};

pub(crate) struct EastmoneyAnnuals(reqwest::Client);
impl EastmoneyAnnuals {
    pub fn new() -> AppResult<Self> {
        Ok(Self(
            reqwest::Client::builder()
                .timeout(Duration::from_secs(12))
                .user_agent("Mozilla/5.0 (compatible; mario/observation)")
                .build()?,
        ))
    }
}

#[async_trait::async_trait]
impl AnnualProvider for EastmoneyAnnuals {
    async fn annuals(&self, symbol: &str) -> AppResult<AnnualHistory> {
        if !is_a_share_stock(symbol) {
            return Err(invalid());
        }
        let filter = format!(r#"(SECURITY_CODE="{}")(REPORT_TYPE="年报")"#, &symbol[..6]);
        let response = self
            .0
            .get("https://datacenter-web.eastmoney.com/api/data/v1/get")
            .header("Referer", "https://data.eastmoney.com/")
            .query(&[
                ("reportName", "RPT_F10_FINANCE_MAINFINADATA"),
                (
                    "columns",
                    "SECUCODE,SECURITY_CODE,REPORT_DATE,REPORT_TYPE,NOTICE_DATE,KCFJCXSYJLR,ROEJQ",
                ),
                ("filter", &filter),
                ("pageSize", "6"),
                ("pageNumber", "1"),
                ("sortColumns", "REPORT_DATE"),
                ("sortTypes", "-1"),
                ("source", "WEB"),
                ("client", "WEB"),
            ])
            .send()
            .await?
            .error_for_status()?;
        let source = response.url().to_string();
        let data = super::read_public_json(response).await?;
        let now = Utc::now();
        Ok(AnnualHistory {
            reports: parse(
                &data,
                symbol,
                now.with_timezone(&chrono_tz::Asia::Shanghai).date_naive(),
            )?,
            source,
            fetched_at: now.to_rfc3339(),
        })
    }
}
fn invalid() -> AppError {
    AppError::MarketData("年度财务指标来源缺失或与标的不符".into())
}
fn date(v: &Value) -> AppResult<NaiveDate> {
    NaiveDate::parse_from_str(
        v.as_str().and_then(|s| s.get(..10)).ok_or_else(invalid)?,
        "%Y-%m-%d",
    )
    .map_err(|_| invalid())
}
fn decimal(v: &Value) -> AppResult<Option<String>> {
    if v.is_null() {
        return Ok(None);
    }
    let text = v
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(|| v.to_string());
    Decimal::from_str_exact(&text)
        .or_else(|_| Decimal::from_scientific(&text))
        .map(|n| Some(n.normalize().to_string()))
        .map_err(|_| invalid())
}
fn parse(data: &Value, symbol: &str, today: NaiveDate) -> AppResult<Vec<AnnualReport>> {
    let result = &data["result"];
    let rows = result["data"].as_array().ok_or_else(invalid)?;
    let count = result["count"].as_u64().ok_or_else(invalid)?;
    if data["success"] != true
        || rows.is_empty()
        || rows.len() as u64 != count.min(6)
        || !is_a_share_stock(symbol)
    {
        return Err(invalid());
    }
    let mut seen = BTreeSet::new();
    let mut reports = Vec::new();
    for row in rows {
        let period = date(&row["REPORT_DATE"])?;
        let disclosed_on = date(&row["NOTICE_DATE"])?;
        if row["SECUCODE"] != symbol.replace(".SS", ".SH")
            || row["SECURITY_CODE"] != symbol[..6]
            || row["REPORT_TYPE"] != "年报"
            || (period.month(), period.day()) != (12, 31)
            || disclosed_on <= period
            || disclosed_on > today
            || !seen.insert(period)
            || row.get("KCFJCXSYJLR").is_none()
            || row.get("ROEJQ").is_none()
        {
            return Err(invalid());
        }
        reports.push(AnnualReport {
            period,
            disclosed_on,
            adjusted_profit: decimal(&row["KCFJCXSYJLR"])?,
            weighted_roe: decimal(&row["ROEJQ"])?,
        });
    }
    reports.sort_by_key(|r| std::cmp::Reverse(r.period));
    Ok(reports)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    const SYMBOL: &str = "600900.SS";
    fn fixture() -> Value {
        let rows: Vec<_> = (2023..=2025)
            .map(|y| {
                json!({
                    "SECUCODE":"600900.SH", "SECURITY_CODE":"600900", "REPORT_TYPE":"年报",
                    "REPORT_DATE":format!("{y}-12-31 00:00:00"),
                    "NOTICE_DATE":format!("{}-04-17 00:00:00",y+1),
                    "PARENTNETPROFIT":999, "KCFJCXSYJLR":"-1.2e+8", "ROEJQ":10.02
                })
            })
            .collect();
        json!({"success":true,"result":{"count":3,"data":rows}})
    }
    #[test]
    fn parses_annual_fields_in_publication_order_and_keeps_null_distinct_from_zero() {
        let mut data = fixture();
        data["result"]["data"][1]["ROEJQ"] = Value::Null;
        data["result"]["data"][2]["KCFJCXSYJLR"] = json!(0);
        let reports = parse(&data, SYMBOL, "2026-04-17".parse().unwrap()).unwrap();
        assert_eq!(reports[0].period.year(), 2025);
        assert_eq!(reports[0].adjusted_profit.as_deref(), Some("0"));
        assert_eq!(reports[0].weighted_roe.as_deref(), Some("10.02"));
        assert!(reports[1].weighted_roe.is_none());
        assert_eq!(reports[2].adjusted_profit.as_deref(), Some("-120000000"));
    }
    #[test]
    fn rejects_mismatched_incomplete_and_future_responses() {
        let today = "2026-12-12".parse().unwrap();
        let invalid = |d: &Value| assert!(parse(d, SYMBOL, today).is_err(), "{d}");
        for (key, value) in [
            ("SECUCODE", "600900.SZ"),
            ("SECURITY_CODE", "000900"),
            ("REPORT_TYPE", "中报"),
            ("NOTICE_DATE", "2027-02-01"),
            ("NOTICE_DATE", "2023-01-01"),
            ("REPORT_DATE", "2024-06-30"),
            ("KCFJCXSYJLR", "--"),
            ("ROEJQ", "12%"),
        ] {
            let mut d = fixture();
            d["result"]["data"][1][key] = json!(value);
            invalid(&d);
        }
        let mut d = fixture();
        d["result"]["data"][0] = d["result"]["data"][1].clone();
        invalid(&d);
        let mut d = fixture();
        d["result"]["count"] = json!(4);
        invalid(&d);
        let mut d = fixture();
        d["result"]["data"][1]
            .as_object_mut()
            .unwrap()
            .remove("ROEJQ");
        invalid(&d);
        invalid(&json!({"success":false,"result":null}));
        assert!(parse(&fixture(), "920001.BJ", today).is_err());
    }
    #[tokio::test]
    #[ignore = "requires the live annual data provider"]
    async fn live_annual_reports() {
        let provider = EastmoneyAnnuals::new().unwrap();
        for s in [SYMBOL, "000333.SZ"] {
            let history = provider.annuals(s).await.unwrap();
            assert!(history
                .source
                .starts_with("https://datacenter-web.eastmoney.com/"));
            assert!(history.reports.len() >= 3);
            for r in history.reports.iter().take(3) {
                assert!(r.adjusted_profit.is_some() && r.weighted_roe.is_some());
            }
            println!(
                "{s} latest annual period {}, {} annual reports",
                history.reports[0].period,
                history.reports.len()
            );
        }
    }
}
