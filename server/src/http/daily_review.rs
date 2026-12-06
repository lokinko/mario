use super::context::DailyReviewContext;
use crate::models::daily_review::{DailyReviewFeedQuery, DailyReviewFeedResponse};
use crate::models::daily_review::{DailyReviewReadInput, DailyReviewReadResult};
use crate::models::daily_review::{DailyReviewRunInput, DailyReviewRunResult};
use crate::models::daily_review::{DailyReviewSettings, DailyReviewTrigger};
use crate::AppError;
use crate::{application::daily_review::DailyReviewService, ports::account::AccountSession};
use axum::extract::Query;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use chrono::NaiveDate;
pub(super) fn router() -> Router {
    Router::new()
        .route("/api/daily-review", get(feed))
        .route("/api/daily-review/settings", put(save_settings))
        .route("/api/daily-review/run", post(run_now))
        .route("/api/daily-review/read", post(mark_read))
}
handlers! {
    feed(s: DailyReviewContext, Query(q): Query<DailyReviewFeedQuery>) -> DailyReviewFeedResponse => DailyReviewService::new(s.account(), s.server()).feed(&q)?;
    save_settings(s: DailyReviewContext, Json(i): Json<DailyReviewSettings>) -> DailyReviewSettings => DailyReviewService::new(s.account(), s.server()).save_settings(&i)?;
    mark_read(s: DailyReviewContext, Json(i): Json<DailyReviewReadInput>) -> DailyReviewReadResult => DailyReviewService::new(s.account(), s.server()).mark_read(i.id.as_deref(), i.all.unwrap_or(false))?;
    run_now(s: DailyReviewContext, input: Option<Json<DailyReviewRunInput>>) -> DailyReviewRunResult => {
        let day = input
            .and_then(|Json(b)| b.review_day)
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .map(|v| NaiveDate::parse_from_str(&v, "%Y-%m-%d").map_err(|_| AppError::Validation("复盘日期必须为 YYYY-MM-DD".into())))
            .transpose()?;
        let svc = DailyReviewService::new(s.account(), s.server());
        let symbols = svc.tracked_symbols()?;
        if !symbols.is_empty() {
            let ann = s.announcements().clone();
            if let Err(error) = s.account().without_account_lock(ann.refresh(&symbols, false)).await? {
                tracing::warn!(%error, "manual daily review announcement refresh failed; using cache");
            }
        }
        svc.run(day, DailyReviewTrigger::Manual, s.announcements().as_ref(), s.dividend_plans().as_ref(), s.executor()).await?
    };
}
