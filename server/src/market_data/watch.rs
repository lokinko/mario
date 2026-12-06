//! Public observation data. Never reads accounts, holdings or transactions.
mod plans;
use crate::models::market::dividends::{DividendBasis, DividendEvent, DividendHistory};
use crate::ports::market::{DividendPlanProvider, SecurityMarketProvider};
use crate::{AppError, AppResult};
use async_trait::async_trait;
use chrono::NaiveDate;
use reqwest::Client;
use serde_json::Value;
use std::{collections::BTreeSet, time::Duration};
use tokio::sync::Semaphore;
st! { pub(crate) struct PublicWatchProvider { client: Client, slots: Semaphore } }
impl PublicWatchProvider {
    pub fn new() -> AppResult<Self> {
        Ok(Self {
            client: Client::builder()
                .timeout(Duration::from_secs(12))
                .user_agent("Mozilla/5.0 (compatible; mario/observation)")
                .build()?,
            slots: Semaphore::new(2),
        })
    }
    async fn dividend_payload(&self, symbol: &str) -> AppResult<(Value, Vec<String>)> {
        let _permit = self.slots.acquire().await.map_err(|_| bad())?;
        distribution_payload(
            &self.client,
            "https://datacenter-web.eastmoney.com/api/data/v1/get",
            symbol,
        )
        .await
    }
}
async fn dividend_page(
    client: &Client,
    base_url: &str,
    symbol: &str,
    page: u64,
) -> AppResult<(Value, String)> {
    let filter = format!("(SECURITY_CODE=\"{}\")", &symbol[..6]);
    let response = client
        .get(base_url)
        .header("Referer", "https://data.eastmoney.com/yjfp/")
        .query(&[
            ("reportName", "RPT_SHAREBONUS_DET"),
            ("columns", "ALL"),
            ("filter", filter.as_str()),
            ("pageSize", "100"),
            ("pageNumber", &page.to_string()),
            ("sortColumns", "REPORT_DATE"),
            ("sortTypes", "-1"),
            ("source", "WEB"),
            ("client", "WEB"),
        ])
        .send()
        .await?
        .error_for_status()?;
    let url = response.url().to_string();
    Ok((super::read_public_json(response).await?, url))
}
pub(super) async fn distribution_payload(
    client: &Client,
    base_url: &str,
    symbol: &str,
) -> AppResult<(Value, Vec<String>)> {
    let (mut payload, source) = dividend_page(client, base_url, symbol, 1).await?;
    let mut sources = vec![source];
    if !(payload["code"] == 9201 && payload["result"].is_null()) {
        let pages = payload["result"]["pages"]
            .as_u64()
            .filter(|n| *n > 0 && *n <= 50)
            .ok_or_else(bad)?;
        if payload["success"] != true {
            return Err(bad());
        }
        for page in 2..=pages {
            let (next, source) = dividend_page(client, base_url, symbol, page).await?;
            append_dividend_page(&mut payload, &next)?;
            sources.push(source);
        }
        payload["result"]["pages"] = Value::from(1);
    }
    Ok((payload, sources))
}
fn bad() -> AppError {
    AppError::MarketData("行情或分红来源不完整，请稍后重新检查".into())
}
fn decimal(value: &Value, absent_zero: bool) -> AppResult<String> {
    if value.is_null() && absent_zero {
        return Ok("0".into());
    }
    let value = value
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| value.to_string());
    let amount = rust_decimal::Decimal::from_str_exact(&value).map_err(|_| bad())?;
    if amount < rust_decimal::Decimal::ZERO {
        return Err(bad());
    }
    Ok(amount.normalize().to_string())
}
fn append_dividend_page(payload: &mut Value, next: &Value) -> AppResult<()> {
    if next["success"] != true
        || next["result"]["pages"] != payload["result"]["pages"]
        || next["result"]["count"] != payload["result"]["count"]
    {
        return Err(bad());
    }
    let rows = next["result"]["data"].as_array().ok_or_else(bad)?;
    payload["result"]["data"]
        .as_array_mut()
        .ok_or_else(bad)?
        .extend(rows.iter().cloned());
    Ok(())
}
pub(super) fn parse_dividends(
    payload: &Value,
    symbol: &str,
    day: NaiveDate,
) -> AppResult<Vec<DividendEvent>> {
    if payload["code"] == 9201 && payload["result"].is_null() {
        return Err(bad());
    }
    let rows = payload["result"]["data"].as_array().ok_or_else(bad)?;
    if payload["success"] != true
        || payload["result"]["pages"] != 1
        || payload["result"]["count"].as_u64() != Some(rows.len() as u64)
    {
        return Err(bad());
    }
    let expected = symbol.replace(".SS", ".SH");
    let mut found = BTreeSet::new();
    let mut events = Vec::new();
    for row in rows {
        if row["SECUCODE"] != expected || row["SECURITY_CODE"] != symbol[..6] {
            return Err(bad());
        }
        if row["ASSIGN_PROGRESS"] != "实施分配" {
            continue;
        }
        let date = row["EX_DIVIDEND_DATE"]
            .as_str()
            .and_then(|s| s.get(..10))
            .ok_or_else(bad)?;
        let date = NaiveDate::parse_from_str(date, "%Y-%m-%d").map_err(|_| bad())?;
        if date > day {
            continue;
        }
        let report_date = row["REPORT_DATE"]
            .as_str()
            .and_then(|s| s.get(..10))
            .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
            .ok_or_else(bad)?;
        if !found.insert((date, report_date)) {
            return Err(bad());
        }
        events.push(DividendEvent {
            report_date: Some(report_date),
            ex_date: date,
            cash_per_ten: decimal(&row["PRETAX_BONUS_RMB"], true)?,
            bonus_per_ten: decimal(&row["BONUS_RATIO"], true)?,
            transfer_per_ten: decimal(&row["IT_RATIO"], true)?,
        });
    }
    events.sort_by_key(|e| e.ex_date);
    Ok(events)
}
#[async_trait]
impl DividendPlanProvider for PublicWatchProvider {
    async fn dividend_plans(
        &self,
        symbol: &str,
        day: NaiveDate,
    ) -> AppResult<Vec<crate::models::market::dividend_plans::DividendPlan>> {
        let (payload, sources) = self.dividend_payload(symbol).await?;
        plans::parse(&payload, symbol, day, &sources)
    }
}
#[async_trait]
impl SecurityMarketProvider for PublicWatchProvider {
    async fn dividends(&self, symbol: &str, day: NaiveDate) -> AppResult<DividendHistory> {
        let (payload, sources) = self.dividend_payload(symbol).await?;
        let history = DividendHistory {
            basis: DividendBasis {
                as_of: day,
                fetched_at: chrono::Utc::now().to_rfc3339(),
            },
            events: parse_dividends(&payload, symbol, day)?,
            sources,
        };
        history.validate()?;
        Ok(history)
    }
}
