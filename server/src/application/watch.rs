//! Account-scoped observation orchestration; financial records remain read-only.
use crate::models::watch::{evaluate, WatchBoard};
use crate::AppResult;
use crate::{ports::market::SecurityMarketProvider, ports::user_account::WatchAccount};
use chrono::{Datelike, NaiveDate, Timelike, Utc};
use std::sync::Arc;
pub fn cutoff() -> NaiveDate {
    let now = Utc::now().with_timezone(&chrono_tz::Asia::Shanghai);
    if now.hour() >= 19 {
        now.date_naive()
    } else {
        now.date_naive() - chrono::Duration::days(1)
    }
}
/// Caller holds one account lock; release it around public network I/O. Recheck
/// each entry before committing so a deleted/edited watch cannot be resurrected.
pub async fn refresh(
    db: &impl WatchAccount,
    provider: Arc<dyn SecurityMarketProvider>,
    force: bool,
) -> AppResult<WatchBoard> {
    let day = cutoff();
    let board = db.watch_board(day)?;
    let rules = board.rules;
    let mut private_dividends = db.watch_dividends_all()?;
    let mut entries = Vec::new();
    for row in board.rows {
        let private = private_dividends
            .remove(&row.entry.input.symbol)
            .or_else(|| db.watch_dividends(&row.entry.input.symbol).ok().flatten());
        let public = provider.dividend_seed(&row.entry.input.symbol, day);
        let catalogue_changed = public
            .as_ref()
            .is_some_and(|h| private.as_ref().is_none_or(|p| h.is_newer_than(p)));
        let history = if catalogue_changed {
            public
        } else {
            private.or(public)
        };
        let price_revision = provider.price_revision(&row.entry.input.symbol);
        let price_changed = price_revision.as_ref().is_some_and(|revision| {
            row.latest.as_ref().and_then(|o| o.price_revision.as_ref()) != Some(revision)
        });
        if force
            || price_changed
            || catalogue_changed
            || history.as_ref().is_none_or(|h| h.basis.as_of < day)
            || row.refresh_failed
            || row.checked_for.as_deref() != Some(day.to_string().as_str())
            || row.latest.as_ref().is_some_and(|o| {
                o.trend_window_years != Some(crate::models::watch::trends::WINDOW_YEARS)
                    || o.dividend_basis.is_none()
                    || o.status == crate::models::watch::WatchStatus::Incomplete
                    || (day.weekday().num_days_from_monday() < 5
                        && o.observed_on < day.to_string()
                        && Utc::now().with_timezone(&chrono_tz::Asia::Shanghai).hour() >= 19)
            })
        {
            entries.push((row.entry, history));
        }
    }
    if entries.is_empty() {
        return db.watch_board(
            Utc::now()
                .with_timezone(&chrono_tz::Asia::Shanghai)
                .date_naive(),
        );
    }
    let results = db
        .without_account_lock(async {
            if force {
                provider.invalidate().await;
            }
            let mut work = tokio::task::JoinSet::new();
            let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(120);
            for (entry, cached) in entries {
                let provider = provider.clone();
                work.spawn(async move {
                    let checked_at = Utc::now().to_rfc3339();
                    let (market, dividends) = tokio::join!(
                        tokio::time::timeout_at(
                            deadline,
                            provider.observation(&entry.input.symbol, day)
                        ),
                        async {
                            if !force && cached.as_ref().is_some_and(|h| h.basis.as_of >= day) {
                                return cached.clone();
                            }
                            match tokio::time::timeout_at(
                                deadline,
                                provider.dividends(&entry.input.symbol, day),
                            )
                            .await
                            {
                                Ok(Ok(history)) => Some(history),
                                Ok(Err(error)) => {
                                    tracing::warn!(symbol = %entry.input.symbol, %error, "watch dividend refresh failed; retaining dated history");
                                    cached
                                }
                                Err(error) => {
                                    tracing::warn!(symbol = %entry.input.symbol, %error, "watch dividend refresh timed out; retaining dated history");
                                    cached
                                }
                            }
                        }
                    );
                    let result = market
                        .unwrap_or_else(|_| {
                            Err(crate::AppError::MarketData("本次收盘检查超时".into()))
                        })
                        .map(|mut data| {
                            if let Some(history) = &dividends {
                                data.dividends = Some(history.events.clone());
                                data.dividend_basis = Some(history.basis.clone());
                                data.sources.extend(history.sources.clone());
                            }
                            evaluate(&rules, &entry.input.symbol, &data, day, checked_at.clone())
                        });
                    (entry, checked_at, result, dividends)
                });
            }
            let mut results = Vec::new();
            while let Some(result) = work.join_next().await {
                match result {
                    Ok(value) => results.push(value),
                    Err(error) => tracing::warn!(%error,"observation task interrupted"),
                }
            }
            results
        })
        .await?;
    for (entry, checked_at, result, dividends) in results {
        if let Err(error) = &result {
            tracing::warn!(symbol = %entry.input.symbol, %error, "watch observation refresh failed; retaining previous result");
        }
        db.save_watch_observation(
            &entry,
            result.as_ref().ok(),
            &checked_at,
            day,
            dividends.as_ref(),
        )?;
    }
    db.watch_board(
        Utc::now()
            .with_timezone(&chrono_tz::Asia::Shanghai)
            .date_naive(),
    )
}
