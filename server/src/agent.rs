//! Stateless AI service. Receives only the backend's frozen, authorized context.
//! It has no database connection, session store, or mutation API.
use crate::models::endpoint::validate_endpoint;
use crate::{
    ai::{InvestmentOrchestrator, ModelProvider, NativeModelProvider},
    authentication::token_matches,
    context,
    models::{
        analysis::{AnalysisRequest, AnalysisResult},
        connection::ModelConfig,
        daily_review::{AiReviewOutcome, DailyReviewPromptInput},
        memory::{DreamInput, DreamOutcome},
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
struct Job {
    request: AnalysisRequest,
    context: context::BuiltContext,
    config: ModelConfig,
    api_key: String,
}

#[derive(Serialize, Deserialize)]
struct DreamJob {
    input: DreamInput,
    config: ModelConfig,
    api_key: String,
}

#[derive(Serialize, Deserialize)]
struct DailyReviewJob {
    input: DailyReviewPromptInput,
    config: ModelConfig,
    api_key: String,
}

pub(crate) struct AgentExecutor;

#[async_trait::async_trait]
impl crate::ports::analysis::AnalysisExecutor for AgentExecutor {
    async fn execute(
        &self,
        config: ModelConfig,
        api_key: Option<String>,
        request: AnalysisRequest,
        context: context::BuiltContext,
    ) -> AppResult<AnalysisResult> {
        self.execute_with_events(config, api_key, request, context, None)
            .await
    }
    async fn execute_stream(
        &self,
        config: ModelConfig,
        api_key: Option<String>,
        request: AnalysisRequest,
        context: context::BuiltContext,
        events: crate::ports::analysis::EventSender,
    ) -> AppResult<AnalysisResult> {
        self.execute_with_events(config, api_key, request, context, Some(events))
            .await
    }
    async fn dream(
        &self,
        config: ModelConfig,
        api_key: Option<String>,
        input: DreamInput,
    ) -> AppResult<DreamOutcome> {
        if let Some((endpoint, token)) = remote_agent(&config)? {
            let job = DreamJob {
                api_key: api_key
                    .ok_or_else(|| AppError::Validation("独立 Agent 需要模型 API Key".into()))?,
                config,
                input,
            };
            let response = agent_client()?
                .post(format!("{endpoint}/dream"))
                .bearer_auth(token)
                .json(&job)
                .send()
                .await?;
            if !response.status().is_success() {
                return Err(AppError::Model(
                    "AI Agent 记忆整理失败，请检查 Agent 服务日志及模型配置".into(),
                ));
            }
            return Ok(response.json().await?);
        }
        let provider = local_provider(config, api_key, None)?;
        crate::ai::dream(provider.as_ref(), &input).await
    }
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
            return Ok(response.json().await?);
        }
        let provider = local_provider(config, api_key, None)?;
        crate::ai::generate_daily_review(provider.as_ref(), &input).await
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
    events: Option<crate::ports::analysis::EventSender>,
) -> AppResult<Box<dyn ModelProvider>> {
    Ok(match config.provider {
        ModelProviderKind::CodexBridge => Box::new(
            crate::ai::bridge::BridgeProvider::new(
                api_key.ok_or_else(|| AppError::Validation("请先配对本机 ChatGPT 桥接".into()))?,
                config.model,
            )
            .with_events(events),
        ),
        ModelProviderKind::Antigravity => Box::new(
            crate::ai::antigravity::AntigravityProvider::new(config.model)?.with_events(events),
        ),
        _ => Box::new(
            NativeModelProvider::new(
                config.provider,
                config.base_url,
                config.model,
                api_key.ok_or_else(|| AppError::Validation("请配置 API Key".into()))?,
            )?
            .with_events(events),
        ),
    })
}

impl AgentExecutor {
    async fn execute_with_events(
        &self,
        config: ModelConfig,
        api_key: Option<String>,
        request: AnalysisRequest,
        context: context::BuiltContext,
        events: Option<crate::ports::analysis::EventSender>,
    ) -> AppResult<AnalysisResult> {
        if let Some((endpoint, token)) = remote_agent(&config)? {
            let job = Job {
                api_key: api_key
                    .ok_or_else(|| AppError::Validation("独立 Agent 需要模型 API Key".into()))?,
                config,
                request,
                context,
            };
            return self.execute_remote(&endpoint, &token, job, events).await;
        }
        let provider = local_provider(config, api_key, events.clone())?;
        let mut orchestrator = InvestmentOrchestrator::new(provider.as_ref());
        if let Some(events) = events {
            orchestrator = orchestrator.with_events(events);
        }
        orchestrator.run(&request, &context).await
    }

    async fn execute_remote(
        &self,
        endpoint: &str,
        token: &str,
        job: Job,
        events: Option<crate::ports::analysis::EventSender>,
    ) -> AppResult<AnalysisResult> {
        let mut response = agent_client()?
            .post(format!(
                "{endpoint}/execute{}",
                if events.is_some() { "/stream" } else { "" }
            ))
            .bearer_auth(token)
            .json(&job)
            .send()
            .await?;
        if !response.status().is_success() {
            return Err(AppError::Model(
                "AI Agent 执行失败，请检查 Agent 服务日志及模型配置".into(),
            ));
        }
        if let Some(events) = events {
            let mut decoder = crate::ai::streaming::SseDecoder::default();
            while let Some(bytes) = response.chunk().await? {
                for data in decoder.feed(&bytes)? {
                    let event: crate::models::inference::AnalysisEvent =
                        serde_json::from_str(&data).map_err(|error| {
                            tracing::warn!(%error, "invalid agent stream event");
                            AppError::Model("Agent 流式事件无效".into())
                        })?;
                    match event {
                        crate::models::inference::AnalysisEvent::Complete { result } => {
                            return Ok(*result)
                        }
                        crate::models::inference::AnalysisEvent::Error { message } => {
                            return Err(AppError::Model(message))
                        }
                        event => {
                            let _ = events.send(event).await;
                        }
                    }
                }
            }
            return Err(AppError::Model("Agent 流连接中断，回答尚未完成".into()));
        }
        Ok(response.json().await?)
    }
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
        .route("/execute", post(run))
        .route("/execute/stream", post(run_stream))
        .route("/dream", post(run_dream))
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
                    let _permit = if matches!(
                        request.uri().path(),
                        "/execute" | "/execute/stream" | "/dream" | "/daily-review"
                    ) {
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
async fn run(Json(job): Json<Job>) -> AppResult<Json<AnalysisResult>> {
    validate_endpoint(&job.config.base_url)?;
    job.request.validate()?;
    let provider = NativeModelProvider::new(
        job.config.provider,
        job.config.base_url,
        job.config.model,
        job.api_key,
    )?;
    let orchestrator = InvestmentOrchestrator::new(&provider);
    Ok(Json(
        tokio::time::timeout(
            crate::models::inference::ANALYSIS_TIMEOUT,
            orchestrator.run(&job.request, &job.context),
        )
        .await
        .map_err(|_| {
            AppError::Model(crate::models::inference::ANALYSIS_TIMEOUT_MESSAGE.into())
        })??,
    ))
}

async fn run_dream(Json(job): Json<DreamJob>) -> AppResult<Json<DreamOutcome>> {
    validate_endpoint(&job.config.base_url)?;
    let provider = NativeModelProvider::new(
        job.config.provider,
        job.config.base_url,
        job.config.model,
        job.api_key,
    )?;
    Ok(Json(
        tokio::time::timeout(
            crate::models::inference::DREAM_TIMEOUT,
            crate::ai::dream(&provider, &job.input),
        )
        .await
        .map_err(|_| AppError::Model(crate::models::inference::DREAM_TIMEOUT_MESSAGE.into()))??,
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

async fn run_stream(
    axum::Extension(permit): axum::Extension<Arc<tokio::sync::OwnedSemaphorePermit>>,
    Json(job): Json<Job>,
) -> AppResult<axum::response::Response> {
    validate_endpoint(&job.config.base_url)?;
    job.request.validate()?;
    let provider = NativeModelProvider::new(
        job.config.provider,
        job.config.base_url,
        job.config.model,
        job.api_key,
    )?;
    let (sender, receiver) = tokio::sync::mpsc::channel(32);
    let provider = provider.with_events(Some(sender.clone()));
    let future = Box::pin(async move {
        let _permit = permit;
        let orchestrator = InvestmentOrchestrator::new(&provider).with_events(sender);
        tokio::time::timeout(
            crate::models::inference::ANALYSIS_TIMEOUT,
            orchestrator.run(&job.request, &job.context),
        )
        .await
        .map_err(|_| AppError::Model(crate::models::inference::ANALYSIS_TIMEOUT_MESSAGE.into()))?
    });
    let mut response =
        axum::response::Sse::new(crate::streaming::response_stream(future, receiver))
            .keep_alive(axum::response::sse::KeepAlive::new())
            .into_response();
    response.headers_mut().insert(
        "x-accel-buffering",
        axum::http::HeaderValue::from_static("no"),
    );
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-store"),
    );
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn agent_runs_json_and_streamed_analysis_against_custom_chat_completions_endpoint() {
        let requests = Arc::new(std::sync::Mutex::new(Vec::new()));
        let captured = requests.clone();
        let app = Router::new().route(
            "/gateway/v1/chat/completions",
            post(move |headers: axum::http::HeaderMap, Json(body): Json<serde_json::Value>| {
                let captured = captured.clone();
                async move {
                    let streaming = body["stream"] == true;
                    let messages = body["messages"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|message| crate::ai::ChatMessage {
                            role: message["role"].as_str().unwrap().into(),
                            content: message["content"].as_str().unwrap().into(),
                        })
                        .collect::<Vec<_>>();
                    captured.lock().unwrap().push((headers, body));
                    let report = crate::ai::council_fixture_reply(&messages);
                    if streaming {
                        let content = report.clone();
                        let stream = async_stream::stream! {
                            yield Ok::<_, std::convert::Infallible>(bytes::Bytes::from(format!("data: {}\n\n", serde_json::json!({"choices":[{"index":0,"delta":{"content":content},"finish_reason":null}]}))));
                            tokio::task::yield_now().await;
                            yield Ok(bytes::Bytes::from("data: {\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n"));
                        };
                        return axum::response::Response::builder().header("content-type", "text/event-stream").body(axum::body::Body::from_stream(stream)).unwrap();
                    }
                    Json(serde_json::json!({
                        "choices":[{"message":{"role":"assistant","content":report},"finish_reason":"stop"}],
                        "usage":{"prompt_tokens":10,"completion_tokens":5}
                    })).into_response()
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let request: AnalysisRequest = serde_json::from_value(serde_json::json!({
            "question":"如何检查集中风险？","workflow":"council","webSearch":false
        }))
        .unwrap();
        let make_job = || Job {
            request: request.clone(),
            context: context::BuiltContext {
                payload: serde_json::json!({
                    "question":"如何检查集中风险？",
                    "facts":{"holdings":{"fund":{"weightPct":"100"}}},
                    "discussionGuide":{"researchChecks":["直接回答当前问题"]}
                }),
                groups: Vec::new(),
                payload_bytes: 40,
                revision: "custom-model-test".into(),
                evidence_items: 0,
                valuation_evidence: Vec::new(),
                evidence_catalog: Vec::new(),
            },
            config: ModelConfig {
                source: Default::default(),
                server_model: None,
                provider: ModelProviderKind::OpenaiChat,
                base_url: format!("http://{address}/gateway/v1/"),
                model: "third-party-model".into(),
                has_api_key: true,
            },
            api_key: "custom-model-test-key".into(),
        };
        let Json(result) = run(Json(make_job())).await.unwrap();
        assert!(result.answer.starts_with("SYNTHESIS 先处理集中风险"));
        assert_eq!(result.transparency.model_calls, 5);
        assert_eq!(result.transparency.provider, "openai-chat");
        assert_eq!(result.transparency.model, "third-party-model");
        let slots = Arc::new(tokio::sync::Semaphore::new(1));
        let permit = Arc::new(slots.clone().try_acquire_owned().unwrap());
        let response = run_stream(axum::Extension(permit), Json(make_job()))
            .await
            .unwrap();
        assert_eq!(slots.available_permits(), 0);
        let body = axum::body::to_bytes(response.into_body(), 1024 * 1024)
            .await
            .unwrap();
        let events = crate::ai::streaming::SseDecoder::default()
            .feed(&body)
            .unwrap();
        assert!(events.iter().any(|data| data.contains("\"type\":\"draft\"")
            && data.contains("\"proposal\":\"SYNTHESIS\"")
            && data.contains("SYNTHESIS 先处理集中风险")));
        let completed = events.last().unwrap();
        assert!(completed.contains("\"type\":\"complete\""));
        assert!(completed.contains("SYNTHESIS 先处理集中风险"));
        assert_eq!(slots.available_permits(), 1);
        server.abort();
        let requests = requests.lock().unwrap();
        assert!(!requests.is_empty());
        for (headers, body) in requests.iter() {
            assert_eq!(headers["authorization"], "Bearer custom-model-test-key");
            assert_eq!(body["model"], "third-party-model");
            assert!(body["messages"].is_array());
            assert!(body.get("tools").is_none());
        }
    }

    #[tokio::test]
    async fn agent_dream_route_returns_proposals_without_touching_storage() {
        let app = Router::new().route(
            "/v1/chat/completions",
            post(|Json(body): Json<serde_json::Value>| async move {
                assert!(body["messages"][0]["content"]
                    .as_str()
                    .unwrap()
                    .contains("你是记忆整理代理"));
                Json(serde_json::json!({
                    "choices":[{"message":{"role":"assistant","content":"{\"operations\":[]}"},"finish_reason":"stop"}],
                    "usage":{"prompt_tokens":10,"completion_tokens":5}
                }))
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let job = DreamJob {
            input: DreamInput {
                analyses: Vec::new(),
                memories: Vec::new(),
            },
            config: ModelConfig {
                source: Default::default(),
                server_model: None,
                provider: ModelProviderKind::OpenaiChat,
                base_url: format!("http://{address}/v1/"),
                model: "third-party-model".into(),
                has_api_key: true,
            },
            api_key: "dream-test-key".into(),
        };
        let Json(outcome) = run_dream(Json(job)).await.unwrap();
        server.abort();
        assert!(outcome.proposal.operations.is_empty());
        assert_eq!(outcome.validation.status, "valid");
        assert_eq!(outcome.calls.len(), 1);
    }

    #[tokio::test]
    async fn remote_agent_executor_round_trips_streamed_and_json_results_with_valuation_floats() {
        let model_app = Router::new().route(
            "/gateway/v1/chat/completions",
            post(|Json(body): Json<serde_json::Value>| async move {
                let streaming = body["stream"] == true;
                let messages = body["messages"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|message| crate::ai::ChatMessage {
                        role: message["role"].as_str().unwrap().into(),
                        content: message["content"].as_str().unwrap().into(),
                    })
                    .collect::<Vec<_>>();
                let report = crate::ai::council_fixture_reply(&messages);
                if streaming {
                    let stream = async_stream::stream! {
                        yield Ok::<_, std::convert::Infallible>(bytes::Bytes::from(format!(
                            "data: {}\n\n",
                            serde_json::json!({"choices":[{"index":0,"delta":{"content":report},"finish_reason":null}]})
                        )));
                        yield Ok(bytes::Bytes::from(
                            "data: {\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n",
                        ));
                    };
                    return axum::response::Response::builder()
                        .header("content-type", "text/event-stream")
                        .body(axum::body::Body::from_stream(stream))
                        .unwrap();
                }
                Json(serde_json::json!({
                    "choices":[{"message":{"role":"assistant","content":report},"finish_reason":"stop"}],
                    "usage":{"prompt_tokens":10,"completion_tokens":5}
                }))
                .into_response()
            }),
        );
        let model_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let model_address = model_listener.local_addr().unwrap();
        let model_server =
            tokio::spawn(async move { axum::serve(model_listener, model_app).await.unwrap() });

        let token = "test-agent-token-0123456789abcdef";
        let slots = Arc::new(tokio::sync::Semaphore::new(2));
        let agent_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let agent_address = agent_listener.local_addr().unwrap();
        let agent_app = router(token.into(), slots.clone());
        let agent_server =
            tokio::spawn(async move { axum::serve(agent_listener, agent_app).await.unwrap() });

        let make_job = || Job {
            request: serde_json::from_value(serde_json::json!({
                "question":"如何检查集中风险？","workflow":"council","webSearch":false
            }))
            .unwrap(),
            context: context::BuiltContext {
                payload: serde_json::json!({
                    "question":"如何检查集中风险？",
                    "facts":{"holdings":{"fund":{"weightPct":100.0,"marketValue":3850.5}}},
                    "discussionGuide":{"researchChecks":["直接回答当前问题"]}
                }),
                groups: Vec::new(),
                payload_bytes: 128,
                revision: "float-valuation-test".into(),
                evidence_items: 0,
                valuation_evidence: vec![crate::models::portfolio::HoldingValuationEvidence {
                    holding_id: "h1".into(),
                    symbol: "600036.SS".into(),
                    quantity: 100.5,
                    unit_price: 38.5,
                    market_value: 3869.25,
                    currency: "CNY".into(),
                    requested_on: "2026-11-20".into(),
                    observed_on: "2026-11-20".into(),
                    staleness_days: 0,
                    provider_code: "test".into(),
                    provider_name: "Test".into(),
                    exchange: "SSE".into(),
                    mic_code: "XSHG".into(),
                    instrument_type: "equity".into(),
                    price_basis: "close".into(),
                    source_url: "https://example.test/quote".into(),
                    methodology_url: "https://example.test/method".into(),
                    disclaimer: String::new(),
                    captured_at: "2026-11-20T08:00:00Z".into(),
                }],
                evidence_catalog: Vec::new(),
            },
            config: ModelConfig {
                source: Default::default(),
                server_model: None,
                provider: ModelProviderKind::OpenaiChat,
                base_url: format!("http://{model_address}/gateway/v1"),
                model: "third-party-model".into(),
                has_api_key: true,
            },
            api_key: "remote-agent-test-key".into(),
        };

        let endpoint = format!("http://{agent_address}");
        let (sender, mut receiver) = tokio::sync::mpsc::channel(64);
        let streamed = AgentExecutor
            .execute_remote(&endpoint, token, make_job(), Some(sender))
            .await
            .unwrap();
        assert!(streamed.answer.starts_with("SYNTHESIS 先处理集中风险"));
        assert_eq!(streamed.workflow_trace.valuation_evidence.len(), 1);
        assert_eq!(
            streamed.workflow_trace.valuation_evidence[0].quantity,
            100.5
        );
        assert_eq!(
            streamed.workflow_trace.valuation_evidence[0].market_value,
            3869.25
        );
        let mut received_draft = false;
        while let Ok(event) = receiver.try_recv() {
            if matches!(event, crate::models::inference::AnalysisEvent::Draft { .. }) {
                received_draft = true;
            }
        }
        assert!(received_draft);

        let direct = AgentExecutor
            .execute_remote(&endpoint, token, make_job(), None)
            .await
            .unwrap();
        assert!(direct.answer.starts_with("SYNTHESIS 先处理集中风险"));
        assert_eq!(direct.workflow_trace.valuation_evidence[0].unit_price, 38.5);
        assert_eq!(slots.available_permits(), 2);

        agent_server.abort();
        model_server.abort();
    }
}
