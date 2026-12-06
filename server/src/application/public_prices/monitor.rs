//! Collection monitoring uses public state only. Reading the dashboard never fetches sources.
use super::PublicPriceService;
use crate::models::market::history::{history_start, HISTORY_YEARS};
use crate::models::market::monitor::PriceCollectionRow;
use crate::models::market::monitor::{PriceCollectionDashboard, PriceCollectionDay};
use crate::models::market::{close, is_mainland_fund};
use crate::{ports::market::PriceUniverseProvider, AppError, AppResult};
use chrono::{DateTime, Utc};
/// The Shanghai composite supplies the mainland trading calendar for lag checks.
const REFERENCE: &str = "000001.SS";
fn market(symbol: &str) -> &'static str {
    if symbol.ends_with(".SS") || symbol.ends_with(".SZ") {
        "cn"
    } else if symbol.ends_with(".HK") {
        "hk"
    } else if !symbol.is_empty() && symbol.bytes().all(|b| b.is_ascii_uppercase() || b == b'-') {
        "us"
    } else {
        "other"
    }
}
impl PublicPriceService {
    pub async fn refresh_universe(&self, source: &dyn PriceUniverseProvider) -> AppResult<()> {
        let token = uuid::Uuid::new_v4().to_string();
        if !self
            .store
            .claim_universe(Utc::now().timestamp_millis(), &token)?
        {
            return Ok(());
        }
        let result =
            tokio::time::timeout(std::time::Duration::from_secs(25), source.constituents())
                .await
                .map_err(|_| AppError::MarketData("沪深300成分表获取超过25秒".into()))
                .and_then(|r| r)
                .and_then(|scope| {
                    scope.validate()?;
                    Ok(scope)
                });
        self.store.finish_universe(&token, &result)?;
        result.map(|_| ())
    }
    pub fn save_collection_day(&self) -> AppResult<()> {
        let data = self.collection_dashboard(7)?;
        self.store.save_monitor_day(&data.summary)
    }
    pub fn collection_dashboard(&self, days: i64) -> AppResult<PriceCollectionDashboard> {
        self.collection_dashboard_at(days, Utc::now())
    }
    fn collection_dashboard_at(
        &self,
        days: i64,
        now: DateTime<Utc>,
    ) -> AppResult<PriceCollectionDashboard> {
        let date = now.with_timezone(&chrono_tz::Asia::Shanghai).date_naive();
        let target = close::completed_day(REFERENCE, date, now);
        let snapshot = self.store.monitor_snapshot(days, &date.to_string())?;
        let mut prices = snapshot
            .prices
            .into_iter()
            .collect::<std::collections::BTreeMap<_, _>>();
        let trading_day = prices
            .get(REFERENCE)
            .and_then(|s| s.history.as_ref())
            .filter(|h| h.completed_through == target)
            .map(|h| h.adjustment_anchor);
        let mut summary = PriceCollectionDay {
            date: date.to_string(),
            updated_at: now.timestamp(),
            ..Default::default()
        };
        let mut entries = Vec::new();
        for member in snapshot.scope.universe.iter().flat_map(|u| &u.members) {
            let state = prices.remove(&member.symbol);
            entries.push((
                member.symbol.clone(),
                member.name.clone(),
                "csi300",
                true,
                state,
            ));
        }
        for (symbol, state) in prices {
            let scope = if symbol == REFERENCE {
                "reference"
            } else {
                "other"
            };
            let tracked = state.tracked;
            entries.push((symbol, String::new(), scope, tracked, Some(state)));
        }
        let mut rows = Vec::new();
        for (symbol, name, scope, tracked, state) in entries {
            let market = market(&symbol);
            let target = close::completed_day(&symbol, date, now);
            let trading_day = if market == "cn" { trading_day } else { None };
            let history = state.as_ref().and_then(|s| s.history.as_ref());
            let attempted = state.as_ref().map_or(0, |s| s.attempted_at);
            let lease = state.as_ref().map_or(0, |s| s.lease_until);
            let mut error = state
                .as_ref()
                .map_or(String::new(), |s| s.last_error.clone());
            let mut codes = Vec::new();
            let fetching = lease > now.timestamp_millis();
            if fetching {
                codes.push("fetch_in_progress".into());
            }
            let status = if !tracked {
                codes.push("tracking_inactive".into());
                "inactive"
            } else if lease > 0 && !fetching {
                codes.push("fetch_interrupted".into());
                error = "上次采集中断，租约已到期，等待自动重试".into();
                "failed"
            } else if !error.is_empty() {
                codes.push("source_failed".into());
                "failed"
            } else if history.is_none() {
                codes.push("history_pending".into());
                "pending"
            } else if history.is_some_and(|h| h.window_start > history_start(h.completed_through)) {
                codes.push("backfill_pending".into());
                "pending"
            } else if history.is_some_and(|h| h.completed_through < target) {
                codes.push("close_check_pending".into());
                "pending"
            } else if history
                .is_some_and(|h| trading_day.is_some_and(|day| h.adjustment_anchor < day))
            {
                codes.push("latest_close_lagging".into());
                "lagging"
            } else if !snapshot.successes.contains(&symbol) {
                codes.push("today_pending".into());
                "pending"
            } else {
                "success"
            };
            if let Some(h) = history {
                if h.missing_close_values {
                    codes.push("missing_close_values".into());
                }
                if h.first_on.is_some_and(|day| {
                    day > history_start(h.completed_through) + chrono::Duration::days(14)
                }) {
                    codes.push("short_history".into());
                }
                if tracked && market == "cn" && trading_day.is_none() {
                    codes.push("trading_calendar_pending".into());
                }
            }
            if tracked {
                summary.expected += 1;
                match status {
                    "success" => summary.successful += 1,
                    "failed" => summary.failed += 1,
                    "lagging" => summary.lagging += 1,
                    _ => summary.pending += 1,
                }
            }
            let instrument_type = history
                .map(|h| h.instrument_type.clone())
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| {
                    if is_mainland_fund(&symbol) {
                        "FUND"
                    } else {
                        ""
                    }
                    .into()
                });
            rows.push(PriceCollectionRow {
                market: market.into(),
                scope: scope.into(),
                instrument_type,
                currency: history.map_or(String::new(), |h| h.currency.clone()),
                tracked,
                symbol,
                name,
                status: status.into(),
                issue_codes: codes,
                error,
                attempted_at: (attempted > 0).then_some(attempted / 1000),
                succeeded_at: history
                    .and_then(|h| DateTime::parse_from_rfc3339(&h.fetched_at).ok())
                    .map(|t| t.timestamp()),
                first_on: history.and_then(|h| h.first_on),
                latest_on: history.map(|h| h.adjustment_anchor),
                bars: history.map_or(0, |h| h.bars),
                provider: history.map_or(String::new(), |h| h.provider_name.clone()),
            });
        }
        let mut daily = snapshot.daily;
        daily.retain(|d| d.date != summary.date);
        daily.insert(0, summary.clone());
        daily.truncate(days as usize);
        Ok(PriceCollectionDashboard {
            generated_at: now.timestamp(),
            years: HISTORY_YEARS,
            target_through: target,
            universe: snapshot.scope.universe,
            universe_attempted_at: (snapshot.scope.attempted_at > 0)
                .then_some(snapshot.scope.attempted_at / 1000),
            universe_error: snapshot.scope.last_error,
            summary,
            rows,
            daily,
        })
    }
}
