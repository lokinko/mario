//! Account price workflows; all network access is supplied through a port.
use crate::models::{market::quotes::SecurityPriceQuery, portfolio::Snapshot};
use crate::{ports::market::SecurityPriceProvider, ports::user_account::ValuationAccount};
use crate::{AppError, AppResult};
use serde::Serialize;
const REFRESH_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(90);
st! { #[derive(Serialize)] #[serde(rename_all = "camelCase")] pub struct RefreshResult { pub snapshot: Snapshot, pub updated_count: usize, pub errors: Vec<String> } }
/// A new position can supply a code and quantity without entering a placeholder price.
pub async fn complete_input(
    mut input: crate::models::portfolio::HoldingInput,
    provider: &dyn SecurityPriceProvider,
) -> AppResult<crate::models::portfolio::HoldingInput> {
    if input.asset_class != "现金"
        && !input.symbol.trim().is_empty()
        && input
            .quantity
            .is_some_and(|q| q.is_finite() && q > 0.0 && q <= 1e15)
        && input.current_price.is_none()
    {
        let quote = provider
            .quote(&SecurityPriceQuery {
                action_from: None,
                symbol: input.symbol.clone(),
                on_date: crate::models::market::today(),
            })
            .await?;
        if !input.currency.trim().eq_ignore_ascii_case(&quote.currency) {
            return Err(AppError::Validation(format!(
                "行情币种 {} 与持仓币种 {} 不一致",
                quote.currency, input.currency
            )));
        }
        input.current_price = Some(quote.close);
        let mut exact =
            input
                .exact_values
                .clone()
                .unwrap_or(crate::models::accounting::HoldingAmounts {
                    price_status: "provisional".into(),
                    market_value: input.market_value.to_string(),
                    cost_basis: input.cost_basis.to_string(),
                    quantity: input.quantity.map(|v| v.to_string()),
                    cost_price: input.cost_price.map(|v| v.to_string()),
                    current_price: None,
                });
        exact.current_price = Some(
            quote
                .exact_close
                .clone()
                .unwrap_or_else(|| quote.close.to_string()),
        );
        exact.price_status = "provisional".into();
        input.exact_values = Some(exact);
        input.valuation_date = quote.requested_on;
    }
    Ok(input)
}
/// The HTTP caller holds one account lock, released only while querying providers.
pub async fn refresh(
    db: &impl ValuationAccount,
    provider: &dyn SecurityPriceProvider,
) -> AppResult<RefreshResult> {
    refresh_inner(db, provider, None).await
}
/// Background work freezes account input, releases the lock for I/O and checks it again.
pub async fn refresh_after_close(
    db: &impl ValuationAccount,
    provider: &dyn SecurityPriceProvider,
    now: chrono::DateTime<chrono::Utc>,
) -> AppResult<RefreshResult> {
    let _lock = db.lock_account()?;
    refresh_inner(db, provider, Some(now)).await
}
async fn refresh_inner(
    db: &impl ValuationAccount,
    provider: &dyn SecurityPriceProvider,
    automatic: Option<chrono::DateTime<chrono::Utc>>,
) -> AppResult<RefreshResult> {
    let deadline = tokio::time::Instant::now() + REFRESH_TIMEOUT;
    let snapshot = db.snapshot()?;
    let day = automatic.map_or_else(crate::models::market::today, |now| {
        now.with_timezone(&chrono_tz::Asia::Shanghai)
            .date_naive()
            .to_string()
    });
    let mut errors = Vec::new();
    let mut updated_count = 0;
    let holdings = snapshot
        .holdings
        .iter()
        .filter(|h| {
            h.quantity.is_some_and(|q| q > 0.0)
                && h.asset_class != "现金"
                && !snapshot.option_contracts.contains_key(&h.id)
                && !h.symbol.trim().is_empty()
        })
        .collect::<Vec<_>>();
    for chunk in holdings.chunks(4) {
        let fetch = |index: usize| {
            let snapshot = &snapshot;
            let holding = chunk.get(index).copied().cloned();
            let day = day.clone();
            async move {
                match holding {
                    Some(holding) => {
                        let query = SecurityPriceQuery {
                            action_from: snapshot
                                .holding_trades
                                .iter()
                                .filter(|t| t.holding_id == holding.id)
                                .map(|t| t.occurred_on.clone())
                                .min(),
                            symbol: holding.symbol.clone(),
                            on_date: day,
                        };
                        let timed_out = || {
                            AppError::MarketData(format!(
                                "本轮价格查询达到 {} 秒时限，已保留原价，请稍后重试",
                                REFRESH_TIMEOUT.as_secs()
                            ))
                        };
                        let result = if tokio::time::Instant::now() >= deadline {
                            Err(timed_out())
                        } else {
                            tokio::time::timeout_at(deadline, provider.quote(&query))
                                .await
                                .unwrap_or_else(|_| Err(timed_out()))
                        };
                        Some((holding, result))
                    }
                    None => None,
                }
            }
        };
        let fetch_chunk = async { tokio::join!(fetch(0), fetch(1), fetch(2), fetch(3)) };
        let (a, b, c, d) = db.without_account_lock(fetch_chunk).await?;
        let current = db.snapshot()?;
        for (holding, quote) in [a, b, c, d].into_iter().flatten() {
            let result = (|| {
                if !current.holding_revisions.contains_key(&holding.id)
                    || current.holding_revisions.get(&holding.id)
                        != snapshot.holding_revisions.get(&holding.id)
                {
                    return Ok(false);
                }
                let quote = quote?;
                if let Some(now) = automatic {
                    let symbol = crate::models::market::canonical_symbol(&holding.symbol)?;
                    let end = crate::models::market::close::completed_day(
                        &symbol,
                        day.parse().unwrap(),
                        now,
                    )
                    .to_string();
                    if quote.observed_on > end {
                        return Err(AppError::MarketData("来源返回了尚未完成的日收盘价".into()));
                    }
                }
                apply_quote(db, &snapshot, &holding, &quote)
            })();
            match result {
                Ok(true) => updated_count += 1,
                Ok(false) => {}
                Err(error) => {
                    errors.push(format!("{}（{}）：{}", holding.name, holding.symbol, error))
                }
            }
        }
    }
    let mut snapshot = db.snapshot()?;
    snapshot.price_refresh_errors = errors.clone();
    Ok(RefreshResult {
        snapshot,
        updated_count,
        errors,
    })
}
fn apply_quote(
    db: &impl ValuationAccount,
    snapshot: &Snapshot,
    holding: &crate::models::portfolio::Holding,
    quote: &crate::models::market::quotes::SecurityPriceQuote,
) -> AppResult<bool> {
    let quantity = holding.quantity.unwrap();
    if snapshot
        .holding_valuations
        .iter()
        .any(|v| v.holding_id == holding.id && v.observed_on > quote.observed_on)
    {
        return Ok(false);
    }
    if !holding.currency.eq_ignore_ascii_case(&quote.currency) {
        return Err(AppError::MarketData(format!(
            "行情币种 {} 与持仓币种 {} 不一致",
            quote.currency, holding.currency
        )));
    }
    if db.check_or_register_corporate_actions(snapshot, &holding.id, quote)? {
        return Err(AppError::MarketData(
            "发现待确认公司行动，已暂停估值，请核对并确认".into(),
        ));
    }
    if snapshot.holding_valuations.iter().any(|v| {
        v.holding_id == holding.id
            && v.quantity == quantity
            && v.unit_price == quote.close
            && v.observed_on == quote.observed_on
            && v.provider_code == quote.provider_code
            && v.price_basis == quote.price_basis
            && v.source_url == quote.source_url
    }) {
        return Ok(false);
    }
    db.apply_verified_holding_valuation(&holding.id, quantity, quote)?;
    Ok(true)
}
/// Snapshot reads adopt only completed database prices, never call a vendor.
pub fn apply_cached(
    db: &impl ValuationAccount,
    provider: &dyn SecurityPriceProvider,
) -> AppResult<Snapshot> {
    let before = db.snapshot()?;
    let today = crate::models::market::today();
    let mut errors = Vec::new();
    let mut changed = false;
    for holding in &before.holdings {
        if holding.asset_class == "现金"
            || holding.symbol.trim().is_empty()
            || !holding.quantity.is_some_and(|q| q > 0.0)
            || before.option_contracts.contains_key(&holding.id)
        {
            continue;
        }
        let result = provider
            .cached_quote(&SecurityPriceQuery {
                symbol: holding.symbol.clone(),
                on_date: today.clone(),
                action_from: None,
            })
            .and_then(|quote| {
                quote
                    .map(|q| apply_quote(db, &before, holding, &q))
                    .transpose()
            });
        match result {
            Ok(Some(true)) => changed = true,
            Ok(_) => {}
            Err(error) => {
                errors.push(format!("{}（{}）：{}", holding.name, holding.symbol, error));
            }
        }
    }
    let mut snapshot = if changed { db.snapshot()? } else { before };
    snapshot.price_refresh_errors = errors;
    Ok(snapshot)
}
