//! Stateless AI service. Receives only the backend's frozen, authorized context.
//! It has no database connection, session store, or mutation API.
use crate::models::endpoint::validate_endpoint;
use crate::{
    ai::{ModelProvider, NativeModelProvider},
    authentication::token_matches,
    models::{
        connection::ModelConfig,
        daily_review::{AiReviewOutcome, DailyReviewPromptInput},
        provider::ModelProviderKind,
    },
    AppError, AppResult,
};
use axum::{
    extract::Request,
    http::header,
    middleware::{self, Next},
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Serialize, Deserialize)]
struct DailyReviewJob {
    input: DailyReviewPromptInput,
    config: ModelConfig,
    api_key: String,
}

pub(crate) struct AgentExecutor;

#[async_trait::async_trait]
impl crate::ports::analysis::AnalysisExecutor for AgentExecutor {
    async fn daily_review(
        &self,
        config: ModelConfig,
        api_key: Option<String>,
        input: DailyReviewPromptInput,
    ) -> AppResult<AiReviewOutcome> {
        if let Some((endpoint, token)) = remote_agent(&config)? {
            let job = DailyReviewJob {
                api_key: api_key
                    .ok_or_else(|| AppError::Validation("独立 Agent 需要模型 API Key".into()))?,
                config,
                input,
            };
            return self
                .execute_remote_daily_review(&endpoint, &token, job)
                .await;
        }
        let provider = local_provider(config, api_key)?;
        crate::ai::generate_daily_review(provider.as_ref(), &input).await
    }
}

impl AgentExecutor {
    async fn execute_remote_daily_review(
        &self,
        endpoint: &str,
        token: &str,
        job: DailyReviewJob,
    ) -> AppResult<AiReviewOutcome> {
        let response = agent_client()?
            .post(format!("{endpoint}/daily-review"))
            .bearer_auth(token)
            .json(&job)
            .send()
            .await?;
        if !response.status().is_success() {
            return Err(AppError::Model(
                "AI Agent 每日复盘失败，请检查 Agent 服务日志及模型配置".into(),
            ));
        }
        Ok(response.json().await?)
    }
}

/// The remote Agent endpoint, unless the model runs locally (ChatGPT bridge or Antigravity CLI).
fn remote_agent(config: &ModelConfig) -> AppResult<Option<(String, String)>> {
    let Some(endpoint) = std::env::var("MARIO_AGENT_URL").ok().filter(|_| {
        !matches!(
            config.provider,
            ModelProviderKind::CodexBridge | ModelProviderKind::Antigravity
        )
    }) else {
        return Ok(None);
    };
    let token = std::env::var("MARIO_AGENT_TOKEN")
        .map_err(|_| AppError::Validation("缺少 Agent 服务令牌".into()))?;
    Ok(Some((endpoint.trim_end_matches('/').to_string(), token)))
}

fn agent_client() -> AppResult<reqwest::Client> {
    static CLIENT: std::sync::LazyLock<Result<reqwest::Client, String>> =
        std::sync::LazyLock::new(|| {
            reqwest::Client::builder()
                .timeout(crate::models::inference::AGENT_HTTP_TIMEOUT)
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .map_err(|error| error.to_string())
        });
    CLIENT.clone().map_err(AppError::Model)
}

fn local_provider(
    config: ModelConfig,
    api_key: Option<String>,
) -> AppResult<Box<dyn ModelProvider>> {
    Ok(match config.provider {
        ModelProviderKind::CodexBridge => Box::new(crate::ai::bridge::BridgeProvider::new(
            api_key.ok_or_else(|| AppError::Validation("请先配对本机 ChatGPT 桥接".into()))?,
            config.model,
        )),
        ModelProviderKind::Antigravity => Box::new(
            crate::ai::antigravity::AntigravityProvider::new(config.model)?,
        ),
        _ => Box::new(NativeModelProvider::new(
            config.provider,
            config.base_url,
            config.model,
            api_key.ok_or_else(|| AppError::Validation("请配置 API Key".into()))?,
        )?),
    })
}

pub async fn serve() -> AppResult<()> {
    let token = std::env::var("MARIO_AGENT_TOKEN").unwrap_or_default();
    if token.len() < 32 {
        return Err(AppError::Validation(
            "MARIO_AGENT_TOKEN 至少需要 32 字符".into(),
        ));
    }
    let slots = Arc::new(tokio::sync::Semaphore::new(4));
    let app = router(token, slots);
    let address = std::env::var("MARIO_AGENT_BIND").unwrap_or_else(|_| "127.0.0.1:4218".into());
    let listener = tokio::net::TcpListener::bind(&address).await?;
    tracing::info!(%address,"stateless AI Agent started");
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
        .layer(middleware::from_fn(
            move |mut request: Request, next: Next| {
                let token = token.clone();
                let slots = slots.clone();
                async move {
                    if !request
                        .headers()
                        .get(header::AUTHORIZATION)
                        .and_then(|h| h.to_str().ok())
                        .and_then(|h| h.strip_prefix("Bearer "))
                        .is_some_and(|v| token_matches(&token, v))
                    {
                        return AppError::Auth("Agent 认证失败".into()).into_response();
                    }
                    let _permit = if request.uri().path() == "/daily-review" {
                        match slots.try_acquire_owned() {
                            Ok(permit) => Some(Arc::new(permit)),
                            Err(_) => {
                                return AppError::Busy("Agent 繁忙，请稍后重试".into())
                                    .into_response()
                            }
                        }
                    } else {
                        None
                    };
                    if let Some(permit) = &_permit {
                        request.extensions_mut().insert(permit.clone());
                    }
                    next.run(request).await
                }
            },
        ))
}

async fn run_daily_review(Json(job): Json<DailyReviewJob>) -> AppResult<Json<AiReviewOutcome>> {
    validate_endpoint(&job.config.base_url)?;
    let provider = NativeModelProvider::new(
        job.config.provider,
        job.config.base_url,
        job.config.model,
        job.api_key,
    )?;
    Ok(Json(
        tokio::time::timeout(
            crate::models::inference::DAILY_REVIEW_TIMEOUT,
            crate::ai::generate_daily_review(&provider, &job.input),
        )
        .await
        .map_err(|_| {
            AppError::Model(crate::models::inference::DAILY_REVIEW_TIMEOUT_MESSAGE.into())
        })??,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::daily_review::ReviewTrackedAsset;
    use crate::ports::analysis::AnalysisExecutor;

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

        // 1. Local in-process execution through AnalysisExecutor::daily_review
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

        // 2. Remote stateless Agent HTTP round-trip (/daily-review + auth + slot release)
        let token = "test-agent-token-0123456789abcdef";
        let slots = Arc::new(tokio::sync::Semaphore::new(2));
        let agent_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let agent_address = agent_listener.local_addr().unwrap();
        let agent_app = router(token.into(), slots.clone());
        let agent_server =
            tokio::spawn(async move { axum::serve(agent_listener, agent_app).await.unwrap() });

        let endpoint = format!("http://{agent_address}");
        let remote = AgentExecutor
            .execute_remote_daily_review(
                &endpoint,
                token,
                DailyReviewJob {
                    input: sample_daily_review_input(),
                    config: config.clone(),
                    api_key: "remote-review-key".into(),
                },
            )
            .await
            .unwrap();
        assert_eq!(remote.model_name, "third-party-model");
        assert_eq!(remote.posts.len(), 1);
        assert_eq!(slots.available_permits(), 2);

        // Unauthorized token is rejected without invoking the upstream model.
        let unauth = AgentExecutor
            .execute_remote_daily_review(
                &endpoint,
                "wrong-token",
                DailyReviewJob {
                    input: sample_daily_review_input(),
                    config,
                    api_key: "remote-review-key".into(),
                },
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
