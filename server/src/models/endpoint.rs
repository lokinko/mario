//! Model endpoint validation shared by providers and execution adapters.
use crate::{AppError, AppResult};
pub fn validate_endpoint(base_url: &str) -> AppResult<()> {
    let url =
        reqwest::Url::parse(base_url).map_err(|_| AppError::Validation("模型地址无效".into()))?;
    reject!(
        !matches!(url.scheme(), "http" | "https")
            || url.host_str().is_none()
            || url.port() == Some(0)
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some(),
        "请填写有效的 HTTP/HTTPS API 基础地址，地址不能包含凭据、查询参数或片段"
    );
    Ok(())
}
