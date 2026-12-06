//! AI analysis execution, streaming and history.
use super::context::AnalysisContext;
use crate::models::analysis::{AnalysisHistoryItem, AnalysisPreview, AnalysisRequest};
use crate::models::analysis::{AnalysisResult, StoredAnalysis};
use crate::AppResult;
use crate::{application::analysis::AnalysisService, ports::ai_records::AnalysisArchive};
use axum::extract::Path;
use axum::routing::{get, post};
use axum::{Json, Router};
use std::sync::Arc;
pub(super) fn router() -> Router {
    Router::new()
        .route("/api/analysis/preview", post(preview_analysis))
        .route("/api/analysis", post(run_analysis))
        .route("/api/analysis/stream", post(stream_analysis))
        .route("/api/analyses", get(analyses))
        .route("/api/analyses/{id}", get(analysis))
}
handlers! {
    run_analysis(s: AnalysisContext, Json(r): Json<AnalysisRequest>) -> AnalysisResult => AnalysisService::new(s.account(), s.server()).execute(r, s.executor()).await?;
    preview_analysis(s: AnalysisContext, Json(r): Json<AnalysisRequest>) -> AnalysisPreview => AnalysisService::new(s.account(), s.server()).preview(&r)?;
    analyses(s: AnalysisContext) -> Vec<AnalysisHistoryItem> => s.archive().analysis_history()?;
    analysis(s: AnalysisContext, Path(id): Path<String>) -> StoredAnalysis => s.archive().analysis(&id)?;
}
async fn stream_analysis(
    state: AnalysisContext,
    Json(request): Json<AnalysisRequest>,
) -> AppResult<axum::response::Response> {
    use axum::response::{sse::KeepAlive, IntoResponse, Sse};
    static SLOTS: std::sync::LazyLock<Arc<tokio::sync::Semaphore>> =
        std::sync::LazyLock::new(|| Arc::new(tokio::sync::Semaphore::new(4)));
    let permit = SLOTS
        .clone()
        .try_acquire_owned()
        .map_err(|_| crate::AppError::Busy("问答繁忙，请稍后重试".into()))?;
    request.validate()?;
    let (sender, receiver) = tokio::sync::mpsc::channel(32);
    let future = Box::pin(async move {
        let _permit = permit;
        AnalysisService::new(state.account(), state.server())
            .execute_stream(request, state.executor(), sender)
            .await
    });
    let mut response = Sse::new(crate::streaming::response_stream(future, receiver))
        .keep_alive(KeepAlive::new().interval(std::time::Duration::from_secs(15)))
        .into_response();
    for (k, v) in [("x-accel-buffering", "no"), ("cache-control", "no-store")] {
        response
            .headers_mut()
            .insert(k, axum::http::HeaderValue::from_static(v));
    }
    Ok(response)
}
