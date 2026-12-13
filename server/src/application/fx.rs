//! Central account FX book; current balances use today's book, ledger events use dated quotes.
use crate::models::fx::FxBook;
use crate::models::market::quotes::{FxRateQuery, FxRateQuote};
use crate::models::market::{today, SUPPORTED_CURRENCIES};
use crate::{ports::market::FxRateProvider, ports::user_account::FxAccount, AppError, AppResult};
use chrono::Utc;
pub async fn refresh(
    db: &impl FxAccount,
    provider: &dyn FxRateProvider,
    force: bool,
) -> AppResult<FxBook> {
    let base = db.snapshot()?.profile.base_currency;
    let mut book = db.fx_book(&base)?;
    let day = today();
    if !force
        && book.requested_on == day
        && Utc::now().timestamp() - book.checked_at < if book.error.is_empty() { 3600 } else { 60 }
    {
        return Ok(book);
    }
    let revision = db.revision()?;
    let fetch = async {
        if force {
            provider.invalidate().await;
        }
        let mut errors = Vec::new();
        for currency in SUPPORTED_CURRENCIES.iter().filter(|c| **c != base) {
            let query = FxRateQuery {
                from_currency: currency.to_string(),
                to_currency: base.clone(),
                on_date: day.clone(),
            };
            let started = std::time::Instant::now();
            let result = provider.quote(&query).await;
            tracing::debug!(target: "mario::timing", stage = "supplier", kind = "fx", elapsed_us = started.elapsed().as_micros() as u64, success = result.is_ok());
            match result {
                Ok(quote) => {
                    book.quotes.retain(|q| q.from_currency != *currency);
                    book.quotes.push(quote);
                }
                Err(error) => errors.push(format!("{currency}：{error}")),
            }
        }
        errors
    };
    let errors = db.without_account_lock(fetch).await?;
    db.require_revision(&revision)?;
    book.requested_on = day;
    book.checked_at = Utc::now().timestamp();
    book.error = errors.join("；");
    db.save_fx_book(&book)?;
    Ok(book)
}
pub async fn historical_quote(
    db: &impl FxAccount,
    provider: &dyn FxRateProvider,
    query: &FxRateQuery,
) -> AppResult<FxRateQuote> {
    let from = query.from_currency.trim().to_ascii_uppercase();
    let to = query.to_currency.trim().to_ascii_uppercase();
    let date = chrono::NaiveDate::parse_from_str(&query.on_date, "%Y-%m-%d")
        .map_err(|_| AppError::Validation("汇率日期必须使用 YYYY-MM-DD".into()))?;
    reject!(
        date.to_string() > today()
            || !SUPPORTED_CURRENCIES.contains(&from.as_str())
            || !SUPPORTED_CURRENCIES.contains(&to.as_str()),
        "汇率币种或日期无效"
    );
    let book = db.fx_book(&to)?;
    if from != to {
        if let Some(manual) = book
            .manual
            .get(&from)
            .filter(|m| m.observed_on.as_str() <= query.on_date.as_str())
        {
            return Ok(FxRateQuote {
                exact_rate: manual
                    .exact_rate
                    .clone()
                    .or_else(|| Some(manual.rate.to_string())),
                from_currency: from,
                to_currency: to,
                rate: manual.rate,
                requested_on: query.on_date.clone(),
                observed_on: manual.observed_on.clone(),
                staleness_days: (date
                    - chrono::NaiveDate::parse_from_str(&manual.observed_on, "%Y-%m-%d")
                        .map_err(|_| AppError::Validation("手动汇率日期无效".into()))?)
                .num_days(),
                provider_code: "user_declared".into(),
                provider_name: "手动汇率".into(),
                source_url: String::new(),
                methodology_url: String::new(),
                disclaimer: "统一汇率设置中手动指定的值".into(),
            });
        }
    }
    if let Some(quote) = db.cached_fx_quote(&from, &to, &query.on_date)? {
        if query.on_date != today() {
            return Ok(quote);
        }
    }
    let quote = if query.on_date == today()
        && book.requested_on == query.on_date
        && Utc::now().timestamp() - book.checked_at < if book.error.is_empty() { 3600 } else { 60 }
    {
        book.quotes.into_iter().find(|q| {
            q.from_currency == from && q.to_currency == to && q.requested_on == query.on_date
        })
    } else {
        None
    };
    let quote = match quote {
        Some(q) => q,
        None => {
            let before = serde_json::to_value(db.fx_book(&to)?)?;
            let started = std::time::Instant::now();
            let result = db.without_account_lock(provider.quote(query)).await?;
            tracing::debug!(target: "mario::timing", stage = "supplier", kind = "fx", elapsed_us = started.elapsed().as_micros() as u64, success = result.is_ok());
            let result = result?;
            reject!(
                serde_json::to_value(db.fx_book(&to)?)? != before,
                Conflict,
                "查询期间汇率设置已变化，请重新查询"
            );
            result
        }
    };
    Ok(quote)
}
