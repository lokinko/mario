use super::context::WatchContext;
use crate::models::watch::calendar::{CalendarBoard, CalendarScope};
use crate::models::watch::catalog::{Catalog, CatalogBoard, CatalogRow, Company};
use crate::models::watch::grid::{GridPlan, GridProjection};
use crate::models::watch::{rules::WatchRules, WatchBoard, WatchEntry, WatchInput, WatchRow};
use crate::ports::account::AccountSession;
use crate::ports::user_account::WatchAccount;
use crate::ports::user_records::WatchManagement;
use crate::AppResult;
use axum::extract::{Path, Query};
use axum::routing::{get, post, put};
use axum::{Json, Router};
pub(super) fn router() -> Router {
    Router::new()
        .route("/api/watch", get(board).put(save))
        .route("/api/watch/catalog", get(catalog).put(save_catalog))
        .route(
            "/api/watch/catalog/{symbol}/observation",
            get(catalog_detail),
        )
        .route("/api/watch/{symbol}/observation", get(detail))
        .route("/api/watch/catalog/refresh", post(refresh_catalog))
        .route("/api/watch/catalog/resolve", post(resolve_company))
        .route("/api/watch/dividend-calendar", get(dividend_calendar))
        .route("/api/watch/refresh", post(refresh))
        .route("/api/watch/rules", put(save_rules))
        .route("/api/watch/{symbol}", axum::routing::delete(remove))
        .route("/api/watch/{symbol}/read", post(read))
        .route("/api/watch/{symbol}/pin", put(pin))
        .route("/api/watch/{symbol}/grid", put(save_grid))
        .route("/api/watch/grid-preview", post(preview_grid))
}
dto! {
    #[derive(Default)] #[serde(deny_unknown_fields)] struct CalendarQuery { #[serde(default)] scope: CalendarScope, from: Option<chrono::NaiveDate> }
    #[serde(deny_unknown_fields)] struct CompanyQuery { query: String }
    #[serde(deny_unknown_fields)] struct CatalogSaveInput { catalog: Catalog, revision: i64 }
    #[serde(deny_unknown_fields)] struct CatalogRefreshInput { industry_id: String }
    #[serde(deny_unknown_fields)] struct WatchRulesSave { rules: WatchRules, expected_rules: WatchRules }
    struct WatchSaveInput { #[serde(flatten)] company: WatchInput, #[serde(default)] if_absent: bool }
    #[serde(deny_unknown_fields)] struct WatchPinInput { pinned: bool }
}
fn current_board(state: &WatchContext) -> AppResult<WatchBoard> {
    let mut board = state.account().watch_board(
        chrono::Utc::now()
            .with_timezone(&chrono_tz::Asia::Shanghai)
            .date_naive(),
    )?;
    state.catalog().screen_personal(&mut board.rows, false);
    Ok(board)
}
fn require_super(state: &WatchContext) -> AppResult<()> {
    if !state.is_superuser() {
        return Err(crate::AppError::Forbidden(
            "仅超级账户可维护公共公司目录".into(),
        ));
    }
    Ok(())
}
fn decorate_catalog(state: &WatchContext, mut b: CatalogBoard) -> AppResult<CatalogBoard> {
    b.can_edit = state.is_superuser();
    b.apply_rules(state.account().watch_rules()?);
    state.catalog().screen_catalog(&mut b.rows, false);
    Ok(b)
}
handlers! {
    dividend_calendar(s: WatchContext, Query(q): Query<CalendarQuery>) -> CalendarBoard => {
        let inputs: Vec<WatchInput> = s.account().watch_entries()?.into_iter().map(|e| e.input).collect();
        s.calendar().board(&inputs, q.scope, q.from.unwrap_or_else(crate::application::dividend_calendar::today))?
    };
    catalog(s: WatchContext) -> CatalogBoard => decorate_catalog(&s, s.catalog().board()?)?;
    detail(s: WatchContext, Path(sym): Path<String>) -> WatchRow => { let mut row=s.account().watch_row(&sym)?; s.catalog().screen_personal(std::slice::from_mut(&mut row),true); row };
    catalog_detail(s: WatchContext, Path(sym): Path<String>) -> CatalogRow => { let mut r = s.catalog().detail(&sym)?; r.apply_rules(&s.account().watch_rules()?); s.catalog().screen_catalog(std::slice::from_mut(&mut r),true); r };
    resolve_company(s: WatchContext, Json(i): Json<CompanyQuery>) -> Company => { require_super(&s)?; s.account().without_account_lock(s.catalog().resolve(&i.query)).await?? };
    save_catalog(s: WatchContext, Json(i): Json<CatalogSaveInput>) -> CatalogBoard => { require_super(&s)?; decorate_catalog(&s, s.catalog().save(&i.catalog, i.revision, s.user_id())?)? };
    refresh_catalog(s: WatchContext, Json(i): Json<CatalogRefreshInput>) -> CatalogBoard => decorate_catalog(&s, s.account().without_account_lock(s.catalog().refresh(Some(&i.industry_id), true)).await??)?;
    board(s: WatchContext) -> WatchBoard => current_board(&s)?;
    save_rules(s: WatchContext, Json(i): Json<WatchRulesSave>) -> WatchBoard => { s.account().save_watch_rules(i.rules, i.expected_rules)?; current_board(&s)? };
    save_grid(s: WatchContext, Path(sym): Path<String>, Json(p): Json<Option<GridPlan>>) -> WatchBoard => { s.account().set_watch_grid(&sym, p)?; current_board(&s)? };
    preview_grid(Json(p): Json<GridPlan>) -> GridProjection => { p.validate()?; p.project() };
    save(s: WatchContext, Json(i): Json<WatchSaveInput>) -> WatchEntry => if i.if_absent { s.account().add_watch_if_missing(i.company)? } else { s.account().save_watch(i.company)? };
    remove(s: WatchContext, Path(sym): Path<String>) -> serde_json::Value => { s.account().delete_watch(&sym)?; serde_json::json!({"ok":true}) };
    read(s: WatchContext, Path(sym): Path<String>) -> serde_json::Value => { s.account().read_watch_alerts(&sym)?; serde_json::json!({"ok":true}) };
    pin(s: WatchContext, Path(sym): Path<String>, Json(i): Json<WatchPinInput>) -> WatchEntry => s.account().set_watch_pinned(&sym, i.pinned)?;
    refresh(s: WatchContext) -> WatchBoard => { let mut b=crate::application::watch::refresh(s.account(), s.provider(), true).await?; s.catalog().screen_personal(&mut b.rows,false); b };
}
