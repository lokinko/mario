//! Stateless AI service. Receives only the backend's frozen, authorized context.
use crate::ai::{ModelProvider, NativeModelProvider};
use crate::models::connection::ModelConfig;
use crate::models::daily_review::{AiReviewOutcome, DailyReviewPromptInput};
use crate::models::endpoint::validate_endpoint;
use crate::models::inference as inf;
use crate::models::provider::ModelProviderKind;
use crate::ports::analysis::AnalysisExecutor;
use crate::{authentication::token_matches, AppError, AppResult as R};
use axum::extract::Request;
use axum::http::header;
use axum::middleware::{self, Next};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{future::Future, sync::Arc, time::Duration};
st! {
    #[derive(Serialize, Deserialize)] struct AgentJob<T> { input: T, config: ModelConfig, api_key: String }
}
pub(crate) struct AgentExecutor;
async fn post_remote<I: Serialize, O: DeserializeOwned>(
    (ep, tok, path, err): (&str, &str, &str, &str),
    config: ModelConfig,
    key: Option<String>,
    input: I,
) -> R<O> {
    let api_key = key.ok_or_else(|| AppError::Validation("独立 Agent 需要模型 API Key".into()))?;
    let resp = agent_client()?
        .post(format!("{ep}{path}"))
        .bearer_auth(tok)
        .json(&AgentJob {
            input,
            config,
            api_key,
        })
        .send()
        .await?;
    reject!(!resp.status().is_success(), Model, err);
    Ok(resp.json().await?)
}
#[async_trait::async_trait]
impl AnalysisExecutor for AgentExecutor {
    async fn daily_review(
        &self,
        c: ModelConfig,
        k: Option<String>,
        i: DailyReviewPromptInput,
    ) -> R<AiReviewOutcome> {
        if let Some((ep, tok)) = remote_agent(&c)? {
            let err = "AI Agent 每日复盘失败，请检查 Agent 服务日志及模型配置";
            return post_remote((&ep, &tok, "/daily-review", err), c, k, i).await;
        }
        crate::ai::generate_daily_review(local_provider(c, k)?.as_ref(), &i).await
    }
}
/// The remote Agent endpoint, unless the model runs locally (ChatGPT bridge or Antigravity CLI).
fn remote_agent(config: &ModelConfig) -> R<Option<(String, String)>> {
    let Some(ep) = std::env::var("MARIO_AGENT_URL").ok().filter(|_| {
        !matches!(
            config.provider,
            ModelProviderKind::CodexBridge | ModelProviderKind::Antigravity
        )
    }) else {
        return Ok(None);
    };
    let tok = std::env::var("MARIO_AGENT_TOKEN")
        .map_err(|_| AppError::Validation("缺少 Agent 服务令牌".into()))?;
    Ok(Some((ep.trim_end_matches('/').to_string(), tok)))
}
fn agent_client() -> R<reqwest::Client> {
    static C: std::sync::LazyLock<Result<reqwest::Client, String>> =
        std::sync::LazyLock::new(|| {
            reqwest::Client::builder()
                .timeout(inf::AGENT_HTTP_TIMEOUT)
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .map_err(|e| e.to_string())
        });
    C.clone().map_err(AppError::Model)
}
fn native_provider(c: ModelConfig, key: String) -> R<NativeModelProvider> {
    validate_endpoint(&c.base_url)?;
    NativeModelProvider::new(c.provider, c.base_url, c.model, key)
}
fn local_provider(c: ModelConfig, key: Option<String>) -> R<Box<dyn ModelProvider>> {
    Ok(match c.provider {
        ModelProviderKind::CodexBridge => {
            let k = key.ok_or_else(|| AppError::Validation("请先配对本机 ChatGPT 桥接".into()))?;
            Box::new(crate::ai::bridge::BridgeProvider::new(k, c.model))
        }
        ModelProviderKind::Antigravity => {
            Box::new(crate::ai::antigravity::AntigravityProvider::new(c.model)?)
        }
        _ => {
            let k = key.ok_or_else(|| AppError::Validation("请配置 API Key".into()))?;
            Box::new(NativeModelProvider::new(
                c.provider, c.base_url, c.model, k,
            )?)
        }
    })
}
async fn with_timeout<T>(dur: Duration, msg: &str, f: impl Future<Output = R<T>>) -> R<T> {
    tokio::time::timeout(dur, f)
        .await
        .map_err(|_| AppError::Model(msg.into()))?
}
pub async fn serve() -> R<()> {
    let token = std::env::var("MARIO_AGENT_TOKEN").unwrap_or_default();
    reject!(token.len() < 32, "MARIO_AGENT_TOKEN 至少需要 32 字符");
    let address = std::env::var("MARIO_AGENT_BIND").unwrap_or_else(|_| "127.0.0.1:4218".into());
    let listener = tokio::net::TcpListener::bind(&address).await?;
    tracing::info!(%address, "stateless AI Agent started");
    let app = router(token, Arc::new(tokio::sync::Semaphore::new(4)));
    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}
fn router(token: String, slots: Arc<tokio::sync::Semaphore>) -> Router {
    Router::new()
        .route(
            "/health",
            get(|| async { Json(serde_json::json!({"status":"ok"})) }),
        )
        .route("/daily-review", post(run_daily_review))
        .layer(axum::extract::DefaultBodyLimit::max(8 * 1024 * 1024))
        .layer(middleware::from_fn(move |mut req: Request, next: Next| {
            let (token, slots) = (token.clone(), slots.clone());
            async move {
                let auth_ok = req
                    .headers()
                    .get(header::AUTHORIZATION)
                    .and_then(|h| h.to_str().ok())
                    .and_then(|h| h.strip_prefix("Bearer "))
                    .is_some_and(|v| token_matches(&token, v));
                if !auth_ok {
                    return AppError::Auth("Agent 认证失败".into()).into_response();
                }
                let _permit = if req.uri().path() == "/daily-review" {
                    match slots.try_acquire_owned() {
                        Ok(p) => Some(Arc::new(p)),
                        Err(_) => {
                            return AppError::Busy("Agent 繁忙，请稍后重试".into()).into_response()
                        }
                    }
                } else {
                    None
                };
                if let Some(p) = &_permit {
                    req.extensions_mut().insert(p.clone());
                }
                next.run(req).await
            }
        }))
}
handlers! {
    run_daily_review(Json(j): Json<AgentJob<DailyReviewPromptInput>>) -> AiReviewOutcome => {
        let p = native_provider(j.config, j.api_key)?;
        with_timeout(inf::DAILY_REVIEW_TIMEOUT, inf::DAILY_REVIEW_TIMEOUT_MESSAGE, crate::ai::generate_daily_review(&p, &j.input)).await?
    };
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::daily_review::ReviewTrackedAsset;

    fn sample_daily_review_input() -> DailyReviewPromptInput {
        DailyReviewPromptInput {
            review_day: "2026-11-20".into(),
            web_search: false,
            portfolio: None,
            assets: vec![ReviewTrackedAsset {
                symbol: "600519.SS".into(),
                name: "贵州茅台".into(),
                asset_class: "股票".into(),
                in_portfolio: true,
                in_watchlist: false,
                currency: "CNY".into(),
                market_value: Some(150000.0),
                weight_pct: Some(25.0),
                unrealized_pnl_pct: Some(7.1),
                day_change_amount: Some(-1800.0),
                day_change_pct: Some(-1.2),
                pct_point_change: Some(-0.3),
                change_kind: "existing".into(),
                valuation_date: "2026-11-20".into(),
            }],
            announcements: Vec::new(),
            dividend_plans: Vec::new(),
            watch_signals: Vec::new(),
        }
    }

    #[tokio::test]
    async fn local_and_remote_agent_round_trip_daily_review_against_custom_chat_endpoint() {
        let requests = Arc::new(std::sync::Mutex::new(Vec::new()));
        let captured = requests.clone();
        let model_app = Router::new().route(
            "/gateway/v1/chat/completions",
            post(
                move |headers: axum::http::HeaderMap, Json(body): Json<serde_json::Value>| {
                    let captured = captured.clone();
                    async move {
                        captured.lock().unwrap().push((headers, body));
                        let reply = serde_json::json!({
                            "posts": [{
                                "kind": "aiInsight",
                                "importance": "high",
                                "title": "贵州茅台单日小幅回撤",
                                "summary": "昨日贵州茅台回落 1.2%，持仓结构保持稳定。",
                                "body": "结合昨日账本变动，持仓权重维持在 25% 附近。",
                                "symbol": "600519.SS",
                                "assetName": "贵州茅台",
                                "tags": ["每日复盘"],
                                "sources": []
                            }]
                        })
                        .to_string();
                        Json(serde_json::json!({
                            "choices": [{"message": {"role": "assistant", "content": reply}, "finish_reason": "stop"}],
                            "usage": {"prompt_tokens": 20, "completion_tokens": 12}
                        }))
                    }
                },
            ),
        );
        let model_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let model_address = model_listener.local_addr().unwrap();
        let model_server =
            tokio::spawn(async move { axum::serve(model_listener, model_app).await.unwrap() });

        let config = ModelConfig {
            source: Default::default(),
            server_model: None,
            provider: ModelProviderKind::OpenaiChat,
            base_url: format!("http://{model_address}/gateway/v1/"),
            model: "third-party-model".into(),
            has_api_key: true,
        };

        let local = AgentExecutor
            .daily_review(
                config.clone(),
                Some("local-review-key".into()),
                sample_daily_review_input(),
            )
            .await
            .unwrap();
        assert_eq!(local.model_name, "third-party-model");
        assert_eq!(local.posts.len(), 1);
        assert_eq!(local.posts[0].title, "贵州茅台单日小幅回撤");

        let token = "test-agent-token-0123456789abcdef";
        let slots = Arc::new(tokio::sync::Semaphore::new(2));
        let agent_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let agent_address = agent_listener.local_addr().unwrap();
        let agent_app = router(token.into(), slots.clone());
        let agent_server =
            tokio::spawn(async move { axum::serve(agent_listener, agent_app).await.unwrap() });

        let endpoint = format!("http://{agent_address}");
        let remote: AiReviewOutcome = post_remote(
            (&endpoint, token, "/daily-review", "remote failed"),
            config.clone(),
            Some("remote-review-key".into()),
            sample_daily_review_input(),
        )
        .await
        .unwrap();
        assert_eq!(remote.model_name, "third-party-model");
        assert_eq!(remote.posts.len(), 1);
        assert_eq!(slots.available_permits(), 2);

        let unauth: R<AiReviewOutcome> = post_remote(
            (&endpoint, "wrong-token", "/daily-review", "remote failed"),
            config,
            Some("remote-review-key".into()),
            sample_daily_review_input(),
        )
        .await;
        assert!(unauth.is_err());

        agent_server.abort();
        model_server.abort();

        let captured = requests.lock().unwrap();
        assert_eq!(captured.len(), 2);
        assert_eq!(captured[0].0["authorization"], "Bearer local-review-key");
        assert_eq!(captured[1].0["authorization"], "Bearer remote-review-key");
        for (_, body) in captured.iter() {
            assert_eq!(body["model"], "third-party-model");
            assert!(body["messages"].is_array());
        }
    }
}
