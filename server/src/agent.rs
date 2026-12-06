//! Stateless AI service. Receives only the backend's frozen, authorized context.
use crate::ai::{InvestmentOrchestrator, ModelProvider, NativeModelProvider};
use crate::models::analysis::{AnalysisRequest as Req, AnalysisResult as Res};
use crate::models::connection::ModelConfig;
use crate::models::daily_review::{AiReviewOutcome, DailyReviewPromptInput};
use crate::models::endpoint::validate_endpoint;
use crate::models::inference as inf;
use crate::models::memory::{DreamInput, DreamOutcome};
use crate::models::provider::ModelProviderKind;
use crate::ports::analysis::{AnalysisExecutor, EventSender};
use crate::{authentication::token_matches, context::BuiltContext, AppError, AppResult as R};
use axum::extract::Request;
use axum::http::header;
use axum::middleware::{self, Next};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{future::Future, sync::Arc, time::Duration};
st! {
    #[derive(Serialize, Deserialize)] struct Job { request: Req, context: BuiltContext, config: ModelConfig, api_key: String }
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
    async fn execute(&self, c: ModelConfig, k: Option<String>, r: Req, x: BuiltContext) -> R<Res> {
        self.execute_with_events(c, k, r, x, None).await
    }
    async fn execute_stream(
        &self,
        c: ModelConfig,
        k: Option<String>,
        r: Req,
        x: BuiltContext,
        ev: EventSender,
    ) -> R<Res> {
        self.execute_with_events(c, k, r, x, Some(ev)).await
    }
    async fn dream(&self, c: ModelConfig, k: Option<String>, i: DreamInput) -> R<DreamOutcome> {
        if let Some((ep, tok)) = remote_agent(&c)? {
            let err = "AI Agent 记忆整理失败，请检查 Agent 服务日志及模型配置";
            return post_remote((&ep, &tok, "/dream", err), c, k, i).await;
        }
        crate::ai::dream(local_provider(c, k, None)?.as_ref(), &i).await
    }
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
        crate::ai::generate_daily_review(local_provider(c, k, None)?.as_ref(), &i).await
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
fn local_provider(
    c: ModelConfig,
    key: Option<String>,
    ev: Option<EventSender>,
) -> R<Box<dyn ModelProvider>> {
    Ok(match c.provider {
        ModelProviderKind::CodexBridge => {
            let k = key.ok_or_else(|| AppError::Validation("请先配对本机 ChatGPT 桥接".into()))?;
            Box::new(crate::ai::bridge::BridgeProvider::new(k, c.model).with_events(ev))
        }
        ModelProviderKind::Antigravity => {
            Box::new(crate::ai::antigravity::AntigravityProvider::new(c.model)?.with_events(ev))
        }
        _ => {
            let k = key.ok_or_else(|| AppError::Validation("请配置 API Key".into()))?;
            Box::new(NativeModelProvider::new(c.provider, c.base_url, c.model, k)?.with_events(ev))
        }
    })
}
async fn with_timeout<T>(dur: Duration, msg: &str, f: impl Future<Output = R<T>>) -> R<T> {
    tokio::time::timeout(dur, f)
        .await
        .map_err(|_| AppError::Model(msg.into()))?
}
impl AgentExecutor {
    async fn execute_with_events(
        &self,
        config: ModelConfig,
        key: Option<String>,
        request: Req,
        context: BuiltContext,
        events: Option<EventSender>,
    ) -> R<Res> {
        if let Some((ep, tok)) = remote_agent(&config)? {
            let api_key =
                key.ok_or_else(|| AppError::Validation("独立 Agent 需要模型 API Key".into()))?;
            return self
                .execute_remote(
                    &ep,
                    &tok,
                    Job {
                        request,
                        context,
                        config,
                        api_key,
                    },
                    events,
                )
                .await;
        }
        let p = local_provider(config, key, events.clone())?;
        let mut o = InvestmentOrchestrator::new(p.as_ref());
        if let Some(ev) = events {
            o = o.with_events(ev);
        }
        o.run(&request, &context).await
    }
    async fn execute_remote(
        &self,
        ep: &str,
        tok: &str,
        job: Job,
        ev: Option<EventSender>,
    ) -> R<Res> {
        let suf = if ev.is_some() { "/stream" } else { "" };
        let mut resp = agent_client()?
            .post(format!("{ep}/execute{suf}"))
            .bearer_auth(tok)
            .json(&job)
            .send()
            .await?;
        reject!(
            !resp.status().is_success(),
            Model,
            "AI Agent 执行失败，请检查 Agent 服务日志及模型配置"
        );
        let Some(events) = ev else {
            return Ok(resp.json().await?);
        };
        let mut dec = crate::ai::streaming::SseDecoder::default();
        while let Some(bytes) = resp.chunk().await? {
            for data in dec.feed(&bytes)? {
                match serde_json::from_str::<inf::AnalysisEvent>(&data).map_err(|error| {
                    tracing::warn!(%error, "invalid agent stream event");
                    AppError::Model("Agent 流式事件无效".into())
                })? {
                    inf::AnalysisEvent::Complete { result } => return Ok(*result),
                    inf::AnalysisEvent::Error { message } => return Err(AppError::Model(message)),
                    e => {
                        let _ = events.send(e).await;
                    }
                }
            }
        }
        Err(AppError::Model("Agent 流连接中断，回答尚未完成".into()))
    }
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
        .route("/execute", post(run))
        .route("/execute/stream", post(run_stream))
        .route("/dream", post(run_dream))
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
                let guarded = matches!(
                    req.uri().path(),
                    "/execute" | "/execute/stream" | "/dream" | "/daily-review"
                );
                let _permit = if guarded {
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
    run(Json(j): Json<Job>) -> Res => {
        j.request.validate()?;
        let p = native_provider(j.config, j.api_key)?;
        with_timeout(inf::ANALYSIS_TIMEOUT, inf::ANALYSIS_TIMEOUT_MESSAGE, InvestmentOrchestrator::new(&p).run(&j.request, &j.context)).await?
    };
    run_dream(Json(j): Json<AgentJob<DreamInput>>) -> DreamOutcome => {
        let p = native_provider(j.config, j.api_key)?;
        with_timeout(inf::DREAM_TIMEOUT, inf::DREAM_TIMEOUT_MESSAGE, crate::ai::dream(&p, &j.input)).await?
    };
    run_daily_review(Json(j): Json<AgentJob<DailyReviewPromptInput>>) -> AiReviewOutcome => {
        let p = native_provider(j.config, j.api_key)?;
        with_timeout(inf::DAILY_REVIEW_TIMEOUT, inf::DAILY_REVIEW_TIMEOUT_MESSAGE, crate::ai::generate_daily_review(&p, &j.input)).await?
    };
}
async fn run_stream(
    axum::Extension(permit): axum::Extension<Arc<tokio::sync::OwnedSemaphorePermit>>,
    Json(j): Json<Job>,
) -> R<axum::response::Response> {
    j.request.validate()?;
    let (tx, rx) = tokio::sync::mpsc::channel(32);
    let p = native_provider(j.config, j.api_key)?.with_events(Some(tx.clone()));
    let fut = Box::pin(async move {
        let _permit = permit;
        let run = InvestmentOrchestrator::new(&p).with_events(tx);
        with_timeout(
            inf::ANALYSIS_TIMEOUT,
            inf::ANALYSIS_TIMEOUT_MESSAGE,
            run.run(&j.request, &j.context),
        )
        .await
    });
    let mut resp = axum::response::Sse::new(crate::streaming::response_stream(fut, rx))
        .keep_alive(axum::response::sse::KeepAlive::new())
        .into_response();
    for (k, v) in [("x-accel-buffering", "no"), ("cache-control", "no-store")] {
        resp.headers_mut()
            .insert(k, axum::http::HeaderValue::from_static(v));
    }
    Ok(resp)
}
