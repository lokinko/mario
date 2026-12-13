use super::context::BridgeContext;
use crate::models::connection::{BridgeMode, CodexBridgeStatus, CodexModel, ModelConfig};
use crate::{ai::bridge, application::codex_bridge, AppError, AppResult};
use axum::http::{header, HeaderMap};
use axum::routing::{get, post};
use axum::{extract::DefaultBodyLimit, Json, Router};
use serde_json::{json, Value};
use std::sync::Arc;
pub(super) fn router() -> Router {
    Router::new()
        .route("/api/codex-bridge", get(status).post(pair).delete(revoke))
        .route("/api/codex-bridge/enable", post(enable))
        .route("/api/codex-bridge/oauth", post(oauth))
}
pub(crate) fn worker_router() -> Router {
    Router::new()
        .route("/api/codex-bridge/worker/poll", post(poll))
        .route("/api/codex-bridge/worker/event", post(event))
        .layer(DefaultBodyLimit::max(8 * 1024 * 1024))
}
dto! {
    #[derive(Default)] #[serde(deny_unknown_fields)] struct OAuthStart { #[serde(default)] new_account: bool }
    struct Poll { runner: String, #[serde(default)] model: String, #[serde(default)] models: Vec<CodexModel>, #[serde(default)] mode: Option<BridgeMode>, #[serde(default)] account_label: Option<String>, #[serde(default)] auth_required: bool }
}
st! { #[derive(serde::Deserialize)] #[serde(rename_all = "camelCase")] struct Output { runner: String, job_id: String, event: bridge::Event } }
fn authenticate(headers: &HeaderMap) -> AppResult<Arc<bridge::Connection>> {
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .ok_or_else(|| AppError::Auth("缺少桥接配对码".into()))?;
    bridge::authenticate(token)
}
handlers! {
    status(s: BridgeContext) -> CodexBridgeStatus => codex_bridge::status(s.account(), s.services().bridges.as_ref())?;
    pair(s: BridgeContext) -> Value => json!({"pairingCode": codex_bridge::pair(s.account(), s.services().bridges.as_ref())?, "expiresInSeconds": 600});
    revoke(s: BridgeContext) -> Value => { codex_bridge::revoke(s.account(), s.services().bridges.as_ref())?; json!({"ok":true}) };
    enable(s: BridgeContext) -> ModelConfig => { codex_bridge::enable(s.account(), s.services().bridges.as_ref())?; crate::application::model_settings::configuration(s.account(), s.services().server.as_ref())? };
    oauth(s: BridgeContext, Json(i): Json<OAuthStart>) -> Value => json!({"url": codex_bridge::start_oauth(s.account(), s.services().bridges.as_ref(), i.new_account).await?});
    poll(h: HeaderMap, Json(i): Json<Poll>) -> Option<bridge::Job> => {
        let conn = authenticate(&h)?;
        if i.auth_required {
            reject!(!i.model.is_empty() || !i.models.is_empty(), "待登录桥接状态字段无效");
            conn.advertise_auth_required(&i.runner)?;
        } else {
            conn.advertise(&i.runner, &i.model, &i.models, i.mode, i.account_label.as_deref())?;
        }
        conn.poll(&i.runner, &i.model).await?
    };
    event(h: HeaderMap, Json(i): Json<Output>) -> Value => json!({"active": authenticate(&h)?.event(&i.runner, &i.job_id, i.event)?});
}
