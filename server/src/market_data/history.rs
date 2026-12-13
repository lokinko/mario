//! Public ten-year history sources; no account data or caches.
use crate::models::market as mm;
use crate::models::market::history::{history_start, DailyPrice, PriceHistory};
use crate::models::market::quotes::SplitEvent;
use crate::ports::market::SecurityHistoryProvider;
use crate::{AppError as E, AppResult, AppResult as R};
use chrono::{DateTime, NaiveDate, Utc};
use reqwest::Client;
use rust_decimal::Decimal;
use serde_json::Value;
use std::{collections::BTreeMap, time::Duration};
mod fund_actions;
mod overseas;
st! { pub(crate) struct PublicMarketSource { client: Client } }
macro_rules! ensure_ok {
    ($c:expr) => {
        if !($c) {
            return Err(bad());
        }
    };
}
pub(super) use ensure_ok;
pub(super) fn cn_today() -> NaiveDate {
    Utc::now()
        .with_timezone(&chrono_tz::Asia::Shanghai)
        .date_naive()
}
fn day_ts(d: NaiveDate) -> String {
    d.and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp()
        .to_string()
}
pub(super) fn parse_ratio_split(day: NaiveDate, ratio: &str) -> R<SplitEvent> {
    let (b, a) = ratio.split_once(':').ok_or_else(bad)?;
    let (b, a) = (decimal(b)?, decimal(a)?);
    ensure_ok!(b > Decimal::ZERO && a > Decimal::ZERO);
    Ok(SplitEvent {
        effective_on: day.to_string(),
        numerator: a.normalize().to_string(),
        denominator: b.normalize().to_string(),
    })
}
impl PublicMarketSource {
    pub fn new() -> R<Self> {
        Ok(Self {
            client: Client::builder()
                .connect_timeout(Duration::from_secs(5))
                .timeout(Duration::from_secs(8))
                .user_agent("Mozilla/5.0 (compatible; mario/public-prices)")
                .build()?,
        })
    }
    async fn json(&self, url: reqwest::Url, referer: Option<&str>) -> R<(Value, String)> {
        for attempt in 0..2 {
            let res = async {
                let mut req = self.client.get(url.clone());
                if let Some(r) = referer {
                    req = req.header("Referer", r);
                }
                let resp = req.send().await?.error_for_status()?;
                let src = resp.url().to_string();
                Ok((super::read_public_json(resp).await?, src))
            }
            .await;
            let retry = matches!(&res, Err(E::Network(e))
                if e.is_connect() || e.is_timeout() || e.is_request() || e.is_body() || e.is_decode()
                    || e.status().is_some_and(|s| s.is_server_error() || s.as_u16() == 429));
            if !retry || attempt == 1 {
                return res;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        unreachable!()
    }
    async fn eastmoney_rows(
        &self,
        sec: &mm::eastmoney::Security,
        through: NaiveDate,
        adj: bool,
    ) -> R<Series> {
        let (secid, beg, end) = (
            sec.secid(),
            history_start(through).format("%Y%m%d").to_string(),
            through.format("%Y%m%d").to_string(),
        );
        let url = self
            .client
            .get("https://push2his.eastmoney.com/api/qt/stock/kline/get")
            .query(&[
                ("secid", secid.as_str()),
                ("klt", "101"),
                ("lmt", "4000"),
                ("fqt", if adj { "1" } else { "0" }),
                ("beg", &beg),
                ("end", &end),
                ("fields1", "f1,f2,f3,f4,f5,f6"),
                ("fields2", "f51,f52,f53"),
            ])
            .build()?
            .url()
            .clone();
        let (payload, url) = self.json(url, Some("https://quote.eastmoney.com/")).await?;
        Ok((parse_rows(&payload, sec, through, adj)?, url))
    }
    async fn domestic(&self, symbol: &str, through: NaiveDate) -> R<PriceHistory> {
        let ss = symbol.ends_with(".SS");
        let sec =
            mm::eastmoney::security(symbol, if ss { "SHH" } else { "SHZ" }).ok_or_else(bad)?;
        let (raw, adj) = tokio::try_join!(
            self.eastmoney_rows(&sec, through, false),
            self.eastmoney_rows(&sec, through, true)
        )?;
        let (splits, urls) = if mm::is_a_share_stock(symbol) {
            let (payload, urls) = super::watch::distribution_payload(
                &self.client,
                "https://datacenter-web.eastmoney.com/api/data/v1/get",
                symbol,
            )
            .await?;
            let mut extra = BTreeMap::<NaiveDate, Decimal>::new();
            for e in super::watch::parse_dividends(&payload, symbol, cn_today())? {
                let v = Decimal::from_str_exact(&e.bonus_per_ten)
                    .map_err(|_| bad())?
                    .checked_add(Decimal::from_str_exact(&e.transfer_per_ten).map_err(|_| bad())?)
                    .ok_or_else(bad)?;
                let sum = extra.entry(e.ex_date).or_default();
                *sum = sum.checked_add(v).ok_or_else(bad)?;
            }
            let splits = extra
                .into_iter()
                .filter(|(_, v)| *v > Decimal::ZERO)
                .map(|(day, v)| {
                    Ok(SplitEvent {
                        effective_on: day.to_string(),
                        numerator: Decimal::from(10)
                            .checked_add(v)
                            .ok_or_else(bad)?
                            .normalize()
                            .to_string(),
                        denominator: "10".into(),
                    })
                })
                .collect::<R<_>>()?;
            (splits, urls)
        } else if mm::is_mainland_fund(symbol) {
            let url = mm::eastmoney_methodology_url(symbol);
            let mut resp = self.client.get(&url).send().await?.error_for_status()?;
            let body = super::read_public_bytes(&mut resp).await?;
            (
                fund_actions::parse(
                    std::str::from_utf8(&body).map_err(|_| bad())?,
                    &symbol[..6],
                    cn_today(),
                )?,
                vec![url],
            )
        } else {
            (vec![], vec![])
        };
        let inst = if mm::is_mainland_fund(symbol) {
            "FUND"
        } else if mm::is_a_share_stock(symbol) {
            "EQUITY"
        } else {
            "INDEX"
        };
        let meta = (
            "CNY",
            if ss { "SHH" } else { "SHZ" },
            if ss { "XSHG" } else { "XSHE" },
            inst,
        );
        build_eastmoney_history(symbol, through, meta, raw, adj, urls, splits)
    }
    async fn yahoo(&self, host: &str, symbol: &str, through: NaiveDate) -> R<PriceHistory> {
        let (p1, p2) = (
            day_ts(history_start(through)),
            day_ts(through + chrono::Duration::days(2)),
        );
        let url = self
            .client
            .get(format!("{host}/v8/finance/chart/{symbol}"))
            .query(&[
                ("period1", p1.as_str()),
                ("period2", &p2),
                ("interval", "1d"),
                ("events", "splits"),
                ("includeAdjustedClose", "true"),
            ])
            .build()?
            .url()
            .clone();
        let (daily, source) = self.json(url, None).await?;
        let (actions, action_source) = self.yahoo_actions(host, symbol).await?;
        parse_yahoo(&daily, &actions, symbol, through, source, action_source)
    }
    async fn yahoo_actions(&self, host: &str, symbol: &str) -> R<(Value, String)> {
        let p2 = (Utc::now() + chrono::Duration::days(2))
            .timestamp()
            .to_string();
        let url = self
            .client
            .get(format!("{host}/v8/finance/chart/{symbol}"))
            .query(&[
                ("period1", "0"),
                ("period2", &p2),
                ("interval", "1mo"),
                ("events", "splits"),
            ])
            .build()?
            .url()
            .clone();
        self.json(url, None).await
    }
}
pub(super) type Series = (BTreeMap<NaiveDate, Option<String>>, String);
pub(super) fn build_eastmoney_history(
    symbol: &str,
    through: NaiveDate,
    (ccy, exch, mic, inst): (&str, &str, &str, &str),
    (raw, raw_url): Series,
    (adj, adj_url): Series,
    action_urls: Vec<String>,
    splits: Vec<SplitEvent>,
) -> R<PriceHistory> {
    PriceHistory {
        symbol: symbol.into(),
        currency: ccy.into(),
        window_start: history_start(through),
        completed_through: through,
        adjustment_anchor: through,
        fetched_at: Utc::now().to_rfc3339(),
        provider_code: "eastmoney".into(),
        provider_name: "东方财富".into(),
        raw_price_basis: "unadjusted_daily_close".into(),
        raw_source_url: raw_url,
        adjusted_source_url: adj_url,
        action_source_urls: action_urls,
        methodology_url: mm::eastmoney_methodology_url(symbol),
        exchange: exch.into(),
        mic_code: mic.into(),
        instrument_type: inst.into(),
        splits,
        bars: raw
            .into_iter()
            .map(|(day, raw_close)| DailyPrice {
                day,
                raw_close,
                adjusted_close: adj.get(&day).cloned().flatten(),
            })
            .collect(),
    }
    .normalize()
}
fn bad() -> E {
    E::MarketData("十年行情的证券、日期、复权序列或公司行动资料不完整".into())
}
fn decimal(v: &str) -> R<Decimal> {
    Decimal::from_str_exact(v)
        .or_else(|_| Decimal::from_scientific(v))
        .map_err(|_| bad())
}
fn parse_rows(
    payload: &Value,
    sec: &mm::eastmoney::Security,
    through: NaiveDate,
    adj: bool,
) -> R<BTreeMap<NaiveDate, Option<String>>> {
    let data = &payload["data"];
    ensure_ok!(payload["rc"] == 0 && data["code"] == sec.code && data["market"] == sec.market);
    let mut rows = BTreeMap::new();
    for v in data["klines"].as_array().ok_or_else(bad)? {
        let f: Vec<_> = v.as_str().ok_or_else(bad)?.split(',').collect();
        ensure_ok!(f.len() == 3);
        let day = f[0].parse::<NaiveDate>().map_err(|_| bad())?;
        if day < history_start(through) || day > through {
            continue;
        }
        let price = if matches!(f[2], "" | "-" | "null") {
            None
        } else {
            let val = decimal(f[2])?;
            ensure_ok!(
                val <= Decimal::from(1_000_000_000_000_000_i64) && (adj || val > Decimal::ZERO)
            );
            (val > Decimal::ZERO).then(|| val.normalize().to_string())
        };
        ensure_ok!(rows.insert(day, price).is_none());
    }
    ensure_ok!(!rows.is_empty());
    Ok(rows)
}
fn chart<'a>(payload: &'a Value, symbol: &str) -> R<&'a Value> {
    ensure_ok!(payload["chart"]["error"].is_null());
    let c = &payload["chart"]["result"][0];
    ensure_ok!(c["meta"]["symbol"]
        .as_str()
        .is_some_and(|s| s.to_uppercase() == symbol));
    Ok(c)
}
fn parse_yahoo(
    daily: &Value,
    actions: &Value,
    symbol: &str,
    through: NaiveDate,
    src: String,
    action_src: String,
) -> R<PriceHistory> {
    let (data, action) = (chart(daily, symbol)?, chart(actions, symbol)?);
    let zone: chrono_tz::Tz = data["meta"]["exchangeTimezoneName"]
        .as_str()
        .ok_or_else(bad)?
        .parse()
        .map_err(|_| bad())?;
    ensure_ok!(
        action["meta"]["currency"] == data["meta"]["currency"]
            && mm::close::matches_timezone(symbol, zone)
            && action["meta"]["exchangeTimezoneName"] == data["meta"]["exchangeTimezoneName"]
    );
    let ccy = data["meta"]["currency"].as_str().ok_or_else(bad)?;
    let pence = matches!(ccy, "GBp" | "GBX");
    let (stamps, closes, adj) = (
        data["timestamp"].as_array().ok_or_else(bad)?,
        data["indicators"]["quote"][0]["close"]
            .as_array()
            .ok_or_else(bad)?,
        data["indicators"]["adjclose"][0]["adjclose"]
            .as_array()
            .ok_or_else(bad)?,
    );
    ensure_ok!(stamps.len() == closes.len() && stamps.len() == adj.len());
    let price = |v: &Value| -> R<Option<String>> {
        if v.is_null() {
            return Ok(None);
        }
        let n = decimal(&v.to_string())?;
        Ok((n > Decimal::ZERO).then(|| {
            (if pence { n / Decimal::from(100) } else { n })
                .normalize()
                .to_string()
        }))
    };
    let mut bars = Vec::new();
    for (i, st) in stamps.iter().enumerate() {
        let day = DateTime::from_timestamp(st.as_i64().ok_or_else(bad)?, 0)
            .ok_or_else(bad)?
            .with_timezone(&zone)
            .date_naive();
        if day >= history_start(through) && day <= through {
            bars.push(DailyPrice {
                day,
                raw_close: price(&closes[i])?,
                adjusted_close: price(&adj[i])?,
            });
        }
    }
    PriceHistory {
        symbol: symbol.into(),
        currency: if pence {
            "GBP".into()
        } else {
            ccy.to_uppercase()
        },
        window_start: history_start(through),
        completed_through: through,
        adjustment_anchor: through,
        fetched_at: Utc::now().to_rfc3339(),
        provider_code: "yahoo".into(),
        provider_name: "Yahoo Finance".into(),
        raw_price_basis: "split_adjusted_daily_close".into(),
        raw_source_url: src.clone(),
        adjusted_source_url: src,
        action_source_urls: vec![action_src],
        methodology_url: mm::METHODOLOGY_URL.into(),
        exchange: data["meta"]["exchangeName"]
            .as_str()
            .ok_or_else(bad)?
            .into(),
        mic_code: String::new(),
        instrument_type: data["meta"]["instrumentType"]
            .as_str()
            .ok_or_else(bad)?
            .into(),
        bars,
        splits: yahoo_splits(action, zone)?,
    }
    .normalize()
}
fn yahoo_splits(action: &Value, zone: chrono_tz::Tz) -> R<Vec<SplitEvent>> {
    ensure_ok!(
        (action["events"].is_null() || action["events"].is_object())
            && (action["events"]["splits"].is_null() || action["events"]["splits"].is_object())
    );
    let mut splits = Vec::new();
    if let Some(events) = action["events"]["splits"].as_object() {
        let today = Utc::now().with_timezone(&zone).date_naive();
        for ev in events.values() {
            let day = DateTime::from_timestamp(ev["date"].as_i64().ok_or_else(bad)?, 0)
                .ok_or_else(bad)?
                .with_timezone(&zone)
                .date_naive();
            if day > today {
                continue;
            }
            let num = |k: &str| -> R<String> {
                let d = decimal(
                    ev[k]
                        .as_str()
                        .map(str::to_owned)
                        .unwrap_or_else(|| ev[k].to_string())
                        .as_str(),
                )?;
                ensure_ok!(d > Decimal::ZERO);
                Ok(d.normalize().to_string())
            };
            splits.push(SplitEvent {
                effective_on: day.to_string(),
                numerator: num("numerator")?,
                denominator: num("denominator")?,
            });
        }
    }
    Ok(splits)
}
async fn coherent_history<D, Y>(
    sym: &str,
    through: NaiveDate,
    em: D,
    yahoo: [Y; 2],
) -> R<PriceHistory>
where
    D: std::future::Future<Output = R<PriceHistory>>,
    Y: std::future::Future<Output = R<PriceHistory>>,
{
    let (mut cand, mut errors) = (None::<PriceHistory>, Vec::new());
    match tokio::time::timeout(Duration::from_secs(24), em).await {
        Ok(Ok(h)) if h.adjustment_anchor == through => return Ok(h),
        Ok(Ok(h)) => cand = Some(h),
        Ok(Err(e)) => {
            tracing::warn!(symbol = sym, error = ?e, "public Eastmoney history failed; trying Yahoo");
            errors.push(format!("东方财富：{}", source_error(&e)));
        }
        Err(_) => errors.push("东方财富：查询超过 24 秒时限".into()),
    }
    let deadline =
        tokio::time::Instant::now() + Duration::from_secs(if cand.is_some() { 8 } else { 16 });
    for (idx, req) in yahoo.into_iter().enumerate() {
        match tokio::time::timeout_at(
            deadline.min(tokio::time::Instant::now() + Duration::from_secs(8)),
            req,
        )
        .await
        {
            Err(_) => errors.push(format!("Yahoo query{}：查询超时", idx + 1)),
            Ok(Ok(h)) if h.adjustment_anchor == through => {
                return Ok(cand
                    .filter(|c| c.adjustment_anchor >= h.adjustment_anchor)
                    .unwrap_or(h))
            }
            Ok(Ok(h))
                if cand
                    .as_ref()
                    .is_none_or(|c| c.adjustment_anchor < h.adjustment_anchor) =>
            {
                cand = Some(h)
            }
            Ok(Ok(_)) => {}
            Ok(Err(e)) => {
                tracing::warn!(symbol = sym, error = ?e, "public Yahoo history failed");
                errors.push(format!("Yahoo query{}：{}", idx + 1, source_error(&e)));
            }
        }
    }
    cand.ok_or_else(|| {
        E::MarketData(format!(
            "本次价格未更新，保留原参考价。{}",
            errors.join("；")
        ))
    })
}
fn source_error(error: &E) -> String {
    let msg = match error {
        E::Network(e) if e.is_timeout() => "请求超时".into(),
        E::Network(e) if e.is_connect() => "服务器连接失败，请检查 DNS、代理及出站网络".into(),
        E::Network(e) => e.status().map_or_else(
            || "网络传输中断（来源可能提前关闭连接）".into(),
            |s| format!("HTTP {}", s.as_u16()),
        ),
        E::Json(_) => "来源响应格式无效".into(),
        _ => error.to_string(),
    };
    let stage = match error {
        E::Network(e) => e.url().and_then(history_request_stage),
        _ => None,
    };
    stage.map_or(msg.clone(), |s| format!("{s}：{msg}"))
}
fn history_request_stage(url: &reqwest::Url) -> Option<&'static str> {
    match url.path() {
        "/api/qt/stock/kline/get" => {
            match url.query_pairs().find(|(k, _)| k == "fqt")?.1.as_ref() {
                "0" => Some("原价日线"),
                "1" => Some("前复权日线"),
                _ => None,
            }
        }
        "/api/data/v1/get" => Some("公司行动资料"),
        p if p.starts_with("/v8/finance/chart/") => Some(
            if url
                .query_pairs()
                .any(|(k, v)| k == "interval" && v == "1mo")
            {
                "公司行动历史"
            } else {
                "日线历史"
            },
        ),
        _ => None,
    }
}
#[async_trait::async_trait]
impl SecurityHistoryProvider for PublicMarketSource {
    async fn history(&self, symbol: &str, through: NaiveDate) -> R<PriceHistory> {
        let s = mm::canonical_symbol(symbol)?;
        coherent_history(
            &s,
            through,
            self.eastmoney_primary(&s, through),
            [
                self.yahoo("https://query1.finance.yahoo.com", &s, through),
                self.yahoo("https://query2.finance.yahoo.com", &s, through),
            ],
        )
        .await
    }
}
#[cfg(test)]
mod tests;
