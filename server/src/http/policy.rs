//! Explicit exceptions to optimistic concurrency.
use axum::http::Method;
pub(crate) fn requires_revision(method: &Method, path: &str) -> bool {
    if method == Method::PUT && path == "/api/watch/catalog" {
        return false;
    }
    method != Method::GET
        && !matches!(
            path,
            "/api/analysis/preview"
                | "/api/activity"
                | "/api/codex-bridge/oauth"
                | "/api/model-config/models"
                | "/api/model-config/test"
                | "/api/financial-operations/resolve"
                | "/api/watch/catalog/resolve"
                | "/api/watch/grid-preview"
        )
}
