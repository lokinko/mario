//! Exact overseas security resolution and independent split evidence; no account state.
use super::{bad, build_eastmoney_history, chart, cn_today, ensure_ok, parse_ratio_split};
use super::{source_error, yahoo_splits, PublicMarketSource};
use crate::models::market as mm;
use crate::models::market::eastmoney::{security, Security};
use crate::models::market::history::PriceHistory;
use crate::models::market::quotes::SplitEvent;
use crate::{AppError as E, AppResult as R};
use chrono::NaiveDate;
use serde_json::Value;
use std::collections::BTreeMap;
st! { #[derive(Debug)] struct Resolved { identity: Security, instrument_type: &'static str, source: String } }
impl Resolved {
    fn action_code(&self) -> String {
        let suf = match self.identity.market {
            116 => "HK",
            105 => "O",
            106 => "N",
            _ => "A",
        };
        format!("{}.{suf}", self.identity.code)
    }
}
fn resolve(payload: &Value, symbol: &str, source: String) -> R<Resolved> {
    let hk = symbol.ends_with(".HK");
    let expected = if hk {
        security(symbol, "HKG").ok_or_else(bad)?.code
    } else {
        symbol.to_owned()
    };
    let mut cands = Vec::new();
    for row in payload["QuotationCodeTable"]["Data"]
        .as_array()
        .ok_or_else(bad)?
    {
        if row["Code"] != expected {
            continue;
        }
        let (exch, inst) = if hk {
            if row["Classify"] != "HK"
                || row["JYS"] != "HK"
                || row["TypeUS"] != "3"
                || !matches!(row["SecurityType"].as_str(), Some("6" | "19"))
            {
                continue;
            }
            ("HKG", "EQUITY")
        } else {
            if row["Classify"] != "UsStock" {
                continue;
            }
            let inst = match row["TypeUS"].as_str() {
                Some("1" | "3") => "EQUITY",
                Some("5") => "ETF",
                _ => continue,
            };
            (row["JYS"].as_str().ok_or_else(bad)?, inst)
        };
        let Some(identity) = security(symbol, exch) else {
            continue;
        };
        let mkt: u16 = row["MktNum"]
            .as_str()
            .ok_or_else(bad)?
            .parse()
            .map_err(|_| bad())?;
        ensure_ok!(mkt == identity.market && row["QuoteID"] == identity.secid());
        cands.push(Resolved {
            identity,
            instrument_type: inst,
            source: source.clone(),
        });
    }
    ensure_ok!(cands.len() == 1);
    Ok(cands.remove(0))
}
async fn get(req: reqwest::RequestBuilder) -> R<(Value, String)> {
    let resp = req.send().await?.error_for_status()?;
    let src = resp.url().to_string();
    Ok((super::super::read_public_json(resp).await?, src))
}
fn page(payload: &Value) -> R<Option<(u64, u64, Vec<Value>)>> {
    if payload["code"] == 9201 && payload["success"] == false && payload["result"].is_null() {
        return Ok(None);
    }
    ensure_ok!(payload["code"] == 0 && payload["success"] == true);
    let r = &payload["result"];
    let (pages, count, rows) = (
        r["pages"].as_u64().ok_or_else(bad)?,
        r["count"].as_u64().ok_or_else(bad)?,
        r["data"].as_array().ok_or_else(bad)?,
    );
    if count == 0 && rows.is_empty() && pages <= 1 {
        return Ok(None);
    }
    ensure_ok!(pages > 0 && pages <= 20 && count.div_ceil(100) == pages && rows.len() <= 100);
    Ok(Some((pages, count, rows.clone())))
}
fn action_rows(rows: &[Value], res: &Resolved, today: NaiveDate) -> R<Vec<SplitEvent>> {
    let (hk, code, mut splits) = (
        res.identity.market == 116,
        res.action_code(),
        BTreeMap::new(),
    );
    for row in rows {
        ensure_ok!(row["SECUCODE"] == code && row["SECURITY_CODE"] == res.identity.code);
        match row[if hk { "SPLIT_PROCESS" } else { "PLAN_PROCESS" }].as_str() {
            Some("实施") => {}
            Some("预案" | "董事会预案" | "股东大会通过" | "取消" | "已取消" | "不实施") => {
                continue
            }
            _ => return Err(bad()),
        }
        let date = row[if hk {
            "EFFECTIVE_DATE"
        } else {
            "EX_DIVIDEND_DATE"
        }]
        .as_str()
        .ok_or_else(bad)?;
        ensure_ok!(
            date.is_ascii()
                && (date.len() == 10 || date.len() == 19 && date.ends_with(" 00:00:00"))
        );
        let day: NaiveDate = date[..10].parse().map_err(|_| bad())?;
        if day > today {
            continue;
        }
        let split = parse_ratio_split(day, row["SPLIT_RATIO"].as_str().ok_or_else(bad)?)?;
        ensure_ok!(splits
            .insert(day, split.clone())
            .is_none_or(|prev| prev == split));
    }
    Ok(splits.into_values().collect())
}
fn supplemental(payload: &Value, symbol: &str, res: &Resolved) -> R<Vec<SplitEvent>> {
    let data = chart(payload, symbol)?;
    let zone: chrono_tz::Tz = data["meta"]["exchangeTimezoneName"]
        .as_str()
        .ok_or_else(bad)?
        .parse()
        .map_err(|_| bad())?;
    ensure_ok!(
        data["meta"]["currency"] == res.identity.currency
            && data["meta"]["instrumentType"] == res.instrument_type
            && mm::close::matches_timezone(symbol, zone)
    );
    yahoo_splits(data, zone)
}
impl PublicMarketSource {
    pub(super) async fn eastmoney_primary(
        &self,
        symbol: &str,
        through: NaiveDate,
    ) -> R<PriceHistory> {
        if mm::is_a_share_stock(symbol) || mm::is_mainland_fund(symbol) || symbol == "000001.SS" {
            return self.domestic(symbol, through).await;
        }
        let input = security(
            symbol,
            if symbol.ends_with(".HK") {
                "HKG"
            } else {
                "NASDAQ"
            },
        )
        .ok_or_else(bad)?
        .code;
        let (payload, src) = get(self
            .client
            .get("https://searchapi.eastmoney.com/api/suggest/get")
            .query(&[
                ("input", input.as_str()),
                ("type", "14"),
                ("count", "10"),
                ("token", "D43BF722C8E33CDC906FB84D85E326E8"),
            ]))
        .await?;
        let res = resolve(&payload, symbol, src)?;
        let (raw, adj) = tokio::try_join!(
            self.eastmoney_rows(&res.identity, through, false),
            self.eastmoney_rows(&res.identity, through, true)
        )?;
        let mut urls = vec![res.source.clone()];
        let splits = match self
            .overseas_actions(
                &res,
                "https://datacenter.eastmoney.com/securities/api/data/v1/get",
            )
            .await
        {
            Ok((Some(s), u)) => {
                urls.extend(u);
                s
            }
            other => {
                match other {
                    Ok((_, u)) => urls.extend(u),
                    Err(e) => {
                        tracing::warn!(symbol, error = ?e, "overseas split archive incomplete; checking Yahoo actions")
                    }
                }
                let (s, u) = self.supplemental_actions(symbol, &res).await?;
                urls.push(u);
                s
            }
        };
        let meta = (
            res.identity.currency,
            res.identity.exchange,
            res.identity.mic,
            res.instrument_type,
        );
        build_eastmoney_history(symbol, through, meta, raw, adj, urls, splits)
    }
    async fn overseas_actions(
        &self,
        res: &Resolved,
        endpoint: &str,
    ) -> R<(Option<Vec<SplitEvent>>, Vec<String>)> {
        let (hk, filter) = (
            res.identity.market == 116,
            format!("(SECUCODE=\"{}\")", res.action_code()),
        );
        let (mut collected, mut urls, mut expected) = (Vec::new(), Vec::new(), None);
        for num in 1..=20 {
            let pnum = num.to_string();
            let (payload, src) = get(self.client.get(endpoint).query(&[
                (
                    "reportName",
                    if hk {
                        "RPT_HKF10_SH_SPLIT"
                    } else {
                        "RPT_USF10_SH_SPLIT"
                    },
                ),
                ("columns", "ALL"),
                ("filter", &filter),
                ("pageNumber", &pnum),
                ("pageSize", "100"),
                (
                    "sortColumns",
                    if hk {
                        "NOTICE_DATE"
                    } else {
                        "EX_DIVIDEND_DATE,NOTICE_DATE"
                    },
                ),
                ("sortTypes", if hk { "-1" } else { "-1,-1" }),
                ("source", "SECURITIES"),
                ("client", "PC"),
            ]))
            .await?;
            urls.push(src);
            let Some((pages, count, rows)) = page(&payload)? else {
                return if num == 1 {
                    Ok((None, urls))
                } else {
                    Err(bad())
                };
            };
            ensure_ok!(expected.is_none_or(|e| e == (pages, count)));
            expected = Some((pages, count));
            ensure_ok!(
                rows.len()
                    == if num < pages {
                        100
                    } else {
                        (count - (pages - 1) * 100) as usize
                    }
            );
            collected.extend(rows);
            if num == pages {
                ensure_ok!(collected.len() as u64 == count);
                return Ok((Some(action_rows(&collected, res, cn_today())?), urls));
            }
        }
        Err(bad())
    }
    async fn supplemental_actions(
        &self,
        symbol: &str,
        res: &Resolved,
    ) -> R<(Vec<SplitEvent>, String)> {
        let mut errors = Vec::new();
        for host in [
            "https://query1.finance.yahoo.com",
            "https://query2.finance.yahoo.com",
        ] {
            match async {
                let (p, s) = self.yahoo_actions(host, symbol).await?;
                Ok((supplemental(&p, symbol, res)?, s))
            }
            .await
            {
                Ok(a) => return Ok(a),
                Err(e) => {
                    tracing::warn!(symbol, error = ?e, "supplemental Yahoo split query failed");
                    errors.push(source_error(&e));
                }
            }
        }
        Err(E::MarketData(format!(
            "拆合股资料未能完成核验（Yahoo 补充）：{}",
            errors.join("；")
        )))
    }
}
#[cfg(test)]
mod tests;
