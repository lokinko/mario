use super::context::PortfolioContext;
use crate::models::accounting::{Allocation, DividendIncome};
use crate::models::daily::{AmountInput, CompareQuery, DailyComparison, DailyHistory};
use crate::models::daily::{EnsureInput, HistoryQuery};
use crate::models::fx::{FxBook, FxOverrideInput};
use crate::models::market::quotes::SecurityPriceQuote;
use crate::models::market::quotes::{FxRateQuery, FxRateQuote, SecurityPriceQuery};
use crate::models::options::OptionPriceInput;
use crate::models::portfolio::VerifiedHoldingValuationInput;
use crate::models::portfolio::{ConfirmCorporateActionInput, FinancialProfile};
use crate::models::portfolio::{HoldingDeleteInput, HoldingInput, HoldingTradeDeleteInput};
use crate::models::portfolio::{HoldingTradeInput, HoldingTradeSummary, HoldingTradeUpdateInput};
use crate::models::portfolio::{ManualCorporateActionInput, Snapshot, TradeRepairInput};
use crate::ports::user_account::{FxAccount, PortfolioAccount, PortfolioState};
use crate::{application::prices, ports::user_records::LedgerAccount, AppResult};
use axum::extract::{Path, Query};
use axum::routing::{get, post, put};
use axum::{Json, Router};
pub(super) fn router() -> Router {
    Router::new()
        .route("/api/snapshot", get(snapshot))
        .route(
            "/api/financial-operations/resolve",
            post(resolve_financial_operation),
        )
        .route("/api/daily-assets/ensure", post(ensure_daily_assets))
        .route("/api/daily-assets", get(daily_assets))
        .route("/api/portfolio/allocation", get(allocation))
        .route("/api/portfolio/dividends", get(dividend_income))
        .route("/api/daily-assets/compare", get(compare_daily_assets))
        .route("/api/holdings/{id}/amount", put(update_holding_amount))
        .route("/api/holdings/{id}/option-price", put(update_option_price))
        .route(
            "/api/holdings/{id}/financial-history",
            get(financial_history),
        )
        .route(
            "/api/holdings/{id}/trade-repair/preview",
            post(preview_trade_repair),
        )
        .route("/api/holdings/{id}/trade-repair", post(repair_trades))
        .route(
            "/api/holdings/{id}/corporate-actions",
            post(declare_corporate_action),
        )
        .route(
            "/api/corporate-actions/{id}/{mode}",
            post(review_corporate_action),
        )
        .route("/api/market-data/fx-rate", get(fx_rate_quote))
        .route("/api/fx-settings", get(fx_settings).put(save_fx_override))
        .route("/api/fx-settings/refresh", post(refresh_fx_settings))
        .route("/api/market-data/security-price", get(security_price_quote))
        .route("/api/profile", put(save_profile))
        .route("/api/holdings", post(add_holding))
        .route("/api/holding-trades", post(save_holding_trade))
        .route(
            "/api/holding-trades/{id}",
            put(update_holding_trade).delete(delete_holding_trade),
        )
        .route(
            "/api/market-data/security/refresh",
            post(refresh_security_prices),
        )
        .route(
            "/api/holdings/{id}",
            put(update_holding).delete(delete_holding),
        )
        .route(
            "/api/holdings/{id}/verified-valuation",
            put(apply_verified_holding_valuation),
        )
}
dto! { struct ResolveFinancialOperation { method: String, path: String, input: serde_json::Value } }
handlers! {
    update_option_price(s: PortfolioContext, Path(id): Path<String>, Json(i): Json<OptionPriceInput>) -> Snapshot => s.account().update_option_price(&id, &i)?;
    financial_history(s: PortfolioContext, Path(id): Path<String>) -> serde_json::Value => s.account().financial_history(&id)?;
    preview_trade_repair(s: PortfolioContext, Path(id): Path<String>, Json(i): Json<TradeRepairInput>) -> HoldingTradeSummary => s.account().preview_trade_repair(&id, &i)?;
    repair_trades(s: PortfolioContext, Path(id): Path<String>, Json(i): Json<TradeRepairInput>) -> Snapshot => s.account().repair_trades(&id, &i)?;
    declare_corporate_action(s: PortfolioContext, Path(id): Path<String>, Json(i): Json<ManualCorporateActionInput>) -> Snapshot => s.account().declare_corporate_action(&id, &i)?;
    review_corporate_action(s: PortfolioContext, Path((id, m)): Path<(String, String)>, Json(i): Json<ConfirmCorporateActionInput>) -> Snapshot => s.account().review_corporate_action(&id, &i, &m)?;
    resolve_financial_operation(s: PortfolioContext, Json(i): Json<ResolveFinancialOperation>) -> serde_json::Value => { let snap = s.account().replay_financial_request(&i.method, &i.path, &i.input)?; serde_json::json!({"committed": snap.is_some(), "snapshot": snap}) };
    refresh_security_prices(s: PortfolioContext) -> prices::RefreshResult => s.portfolio().refresh_prices().await?;
    fx_rate_quote(s: PortfolioContext, Query(q): Query<FxRateQuery>) -> FxRateQuote => s.portfolio().fx_quote(&q).await?;
    security_price_quote(s: PortfolioContext, Query(q): Query<SecurityPriceQuery>) -> SecurityPriceQuote => s.portfolio().preview_security_quote(&q).await?;
    apply_verified_holding_valuation(s: PortfolioContext, Path(id): Path<String>, Json(i): Json<VerifiedHoldingValuationInput>) -> Snapshot => s.portfolio().verify_valuation(&id, i).await?;
    save_profile(s: PortfolioContext, Json(i): Json<FinancialProfile>) -> Snapshot => s.account().save_profile(&i)?;
    add_holding(s: PortfolioContext, Json(i): Json<HoldingInput>) -> Snapshot => s.portfolio().save_holding(None, i).await?;
    update_holding(s: PortfolioContext, Path(id): Path<String>, Json(i): Json<HoldingInput>) -> Snapshot => s.portfolio().save_holding(Some(&id), i).await?;
    save_holding_trade(s: PortfolioContext, Json(i): Json<HoldingTradeInput>) -> Snapshot => s.account().save_holding_trade(&i)?;
    update_holding_trade(s: PortfolioContext, Path(id): Path<String>, Json(i): Json<HoldingTradeUpdateInput>) -> Snapshot => s.account().update_holding_trade(&id, &i)?;
    delete_holding_trade(s: PortfolioContext, Path(id): Path<String>, Json(i): Json<HoldingTradeDeleteInput>) -> Snapshot => s.account().delete_holding_trade(&id, &i)?;
    ensure_daily_assets(s: PortfolioContext, Json(i): Json<EnsureInput>) -> DailyHistory => s.portfolio().ensure_daily(&i).await?;
    daily_assets(s: PortfolioContext, Query(q): Query<HistoryQuery>) -> DailyHistory => s.account().daily_history(&q)?;
    dividend_income(s: PortfolioContext) -> DividendIncome => crate::application::portfolio::dividend_income(s.account(), s.provider()).await?;
    allocation(s: PortfolioContext) -> Allocation => crate::application::portfolio::allocation(s.account(), s.catalog())?;
    compare_daily_assets(s: PortfolioContext, Query(q): Query<CompareQuery>) -> DailyComparison => s.account().daily_compare(&q)?;
    update_holding_amount(s: PortfolioContext, Path(id): Path<String>, Json(i): Json<AmountInput>) -> Snapshot => s.account().update_holding_amount(&id, &i)?;
    fx_settings(s: PortfolioContext) -> FxBook => s.account().fx_book(&s.account().base_currency()?)?;
    refresh_fx_settings(s: PortfolioContext) -> FxBook => s.portfolio().refresh_fx(true).await?;
    save_fx_override(s: PortfolioContext, Json(i): Json<FxOverrideInput>) -> FxBook => s.portfolio().save_fx_override(&i).await?;
}
async fn snapshot(state: PortfolioContext) -> AppResult<axum::response::Response> {
    use axum::response::IntoResponse;
    let started = std::time::Instant::now();
    let snapshot = state.portfolio().snapshot()?;
    tracing::debug!(target: "mario::timing", stage = "snapshot", elapsed_us = started.elapsed().as_micros() as u64);
    let started = std::time::Instant::now();
    let response = Json(snapshot).into_response();
    tracing::debug!(target: "mario::timing", stage = "snapshot_serialize", elapsed_us = started.elapsed().as_micros() as u64, status = response.status().as_u16());
    Ok(response)
}
async fn delete_holding(
    state: PortfolioContext,
    Path(id): Path<String>,
    body: axum::body::Bytes,
) -> AppResult<Json<Snapshot>> {
    let input = if body.is_empty() {
        HoldingDeleteInput::default()
    } else {
        serde_json::from_slice(&body)
            .map_err(|_| crate::AppError::Validation("删除持仓请求格式无效".into()))?
    };
    Ok(Json(state.account().delete_holding(&id, &input)?))
}
