use super::provider::{
    citation_claim, is_safe_http_url, ChatMessage, ModelCompletion, ModelProvider,
    SearchCompletion, SearchSource,
};
use crate::error::{AppError, AppResult};
use crate::models::provider::ModelProviderKind;
use async_trait::async_trait;
use reqwest::Client;
use serde_json::{json, Value};
use std::time::Duration;
st! {
    pub struct NativeModelProvider { client: Client, protocol: ModelProviderKind, base_url: String, model: String, api_key: String }
    struct UpstreamFailure { status: u16, quota: bool, known_rate_limit: bool, retry_after: Option<Duration> }
}
impl NativeModelProvider {
    pub fn new(
        protocol: ModelProviderKind,
        base_url: String,
        model: String,
        api_key: String,
    ) -> AppResult<Self> {
        reject!(
            !protocol.is_native(),
            "请选择 OpenAI Chat Completions、OpenAI Responses 或 Anthropic Messages"
        );
        reject!(
            api_key.trim().is_empty() || model.trim().is_empty(),
            "请先配置模型名称和 API Key"
        );
        crate::models::endpoint::validate_endpoint(&base_url)?;
        static CLIENT: std::sync::LazyLock<Result<Client, String>> =
            std::sync::LazyLock::new(|| {
                Client::builder()
                    .redirect(reqwest::redirect::Policy::none())
                    .connect_timeout(Duration::from_secs(10))
                    .timeout(Duration::from_secs(120))
                    .build()
                    .map_err(|e| e.to_string())
            });
        Ok(Self {
            client: CLIENT.clone().map_err(AppError::Model)?,
            protocol,
            base_url: base_url.trim_end_matches('/').into(),
            model,
            api_key,
        })
    }
    fn build_body(&self, messages: Vec<ChatMessage>, search: bool, stream: bool) -> Value {
        let mut body = match self.protocol {
            ModelProviderKind::Anthropic => {
                let sys = messages
                    .iter()
                    .filter(|m| m.role == "system")
                    .map(|m| m.content.as_str())
                    .collect::<Vec<_>>()
                    .join("\n\n");
                let turns: Vec<_> = messages
                    .into_iter()
                    .filter(|m| m.role != "system")
                    .collect();
                json!({"model": self.model, "system": sys, "messages": turns, "max_tokens": 8192})
            }
            ModelProviderKind::OpenaiChat => {
                json!({"model": self.model, "messages": messages, "stream": stream})
            }
            _ => json!({"model": self.model, "input": messages, "store": false}),
        };
        if stream {
            body["stream"] = json!(true);
            if self.protocol == ModelProviderKind::OpenaiChat {
                body["stream_options"] = json!({"include_usage": true});
            }
        }
        if search {
            body["tools"] = if self.protocol == ModelProviderKind::Anthropic {
                json!([{"type": "web_search_20250305", "name": "web_search", "max_uses": 5}])
            } else {
                json!([{"type": "web_search"}])
            };
        }
        body
    }
    async fn send_request(&self, body: &Value) -> AppResult<(reqwest::Response, usize)> {
        let ep = match self.protocol {
            ModelProviderKind::Anthropic => "messages",
            ModelProviderKind::OpenaiChat => "chat/completions",
            _ => "responses",
        };
        let (url, started, budget) = (
            format!("{}/{ep}", self.base_url),
            tokio::time::Instant::now(),
            Duration::from_secs(45),
        );
        for attempt in 0..3 {
            let req = self.client.post(&url).json(body);
            let req = if self.protocol == ModelProviderKind::Anthropic {
                req.header("x-api-key", &self.api_key)
                    .header("anthropic-version", "2023-06-01")
            } else {
                req.bearer_auth(&self.api_key)
            };
            let res = if attempt == 0 {
                req.send().await
            } else {
                tokio::time::timeout(budget.saturating_sub(started.elapsed()), req.send())
                    .await
                    .map_err(|_| {
                        AppError::Model("模型服务重试等待超时（45 秒），请稍后重试".into())
                    })?
            };
            let (delay, fail_err) = match res {
                Ok(r) if r.status().is_success() => return Ok((r, attempt + 1)),
                Ok(r) => {
                    let f = UpstreamFailure::read(r).await;
                    if !f.retryable() || attempt == 2 {
                        return Err(f.error(self.protocol.as_str(), attempt + 1));
                    }
                    let d = f
                        .retry_after
                        .unwrap_or(Duration::from_secs(2_u64 << attempt))
                        + Duration::from_millis(rand::random::<u64>() % 251);
                    (d, f.error(self.protocol.as_str(), attempt + 1))
                }
                Err(e) if e.is_connect() => {
                    let d = Duration::from_secs(2_u64 << attempt)
                        + Duration::from_millis(rand::random::<u64>() % 251);
                    let err = AppError::Model(format!(
                        "{} 模型服务连接无法建立（已尝试 {} 次），请检查网络或稍后重试。",
                        self.protocol.as_str(),
                        attempt + 1
                    ));
                    if attempt == 2 {
                        return Err(err);
                    }
                    (d, err)
                }
                Err(e) => return Err(e.into()),
            };
            if delay > Duration::from_secs(30) || started.elapsed().saturating_add(delay) > budget {
                return Err(fail_err);
            }
            tokio::time::sleep(delay).await;
        }
        unreachable!()
    }
    async fn generate(
        &self,
        messages: Vec<ChatMessage>,
        search: bool,
    ) -> AppResult<SearchCompletion> {
        tokio::time::timeout(
            Duration::from_secs(120),
            self.generate_inner(messages, search),
        )
        .await
        .map_err(|_| AppError::Model("模型请求超时（含限流等待），请稍后重试或缩小问题".into()))?
    }
    async fn generate_inner(
        &self,
        messages: Vec<ChatMessage>,
        search: bool,
    ) -> AppResult<SearchCompletion> {
        let (anth, chat) = (
            self.protocol == ModelProviderKind::Anthropic,
            self.protocol == ModelProviderKind::OpenaiChat,
        );
        reject!(chat && search, "Chat Completions 接口不支持原生网页搜索，请关闭联网查找或使用支持搜索的 Responses / Messages 接口");
        let (mut body, mut res) = (
            self.build_body(messages, search, false),
            SearchCompletion::default(),
        );
        for _ in 0..3 {
            let (resp, attempts) = self.send_request(&body).await?;
            res.api_calls += attempts;
            let p: Value = resp.json().await?;
            if p.get("error").is_some_and(|v| !v.is_null()) {
                return Err(event_error(&p, self.protocol.as_str(), res.api_calls));
            }
            add_usage(
                &mut res.usage.input_tokens,
                p["usage"][if chat {
                    "prompt_tokens"
                } else {
                    "input_tokens"
                }]
                .as_u64(),
            );
            add_usage(
                &mut res.usage.output_tokens,
                p["usage"][if chat {
                    "completion_tokens"
                } else {
                    "output_tokens"
                }]
                .as_u64(),
            );
            if anth {
                parse_anthropic(&p, &mut res);
                match p["stop_reason"].as_str() {
                    Some("end_turn" | "stop_sequence") => return finish(res, search),
                    Some("pause_turn") if search => {
                        let blocks = p["content"]
                            .as_array()
                            .ok_or_else(|| AppError::Model("搜索暂停响应缺少内容".into()))?;
                        body["messages"]
                            .as_array_mut()
                            .unwrap()
                            .push(json!({"role": "assistant", "content": blocks}));
                    }
                    _ => {
                        return Err(AppError::Model(
                            "模型输出未完成（可能达到长度上限），请缩小问题后重试".into(),
                        ))
                    }
                }
            } else if chat {
                let c = &p["choices"][0];
                reject!(
                    c["finish_reason"] != "stop",
                    Model,
                    "Chat Completions 输出未完成，请重试或缩小问题"
                );
                res.content = c["message"]["content"].as_str().unwrap_or_default().into();
                return finish(res, false);
            } else {
                reject!(
                    p["status"] != "completed",
                    Model,
                    "Responses 输出未完成，请重试或缩小问题"
                );
                parse_openai(&p, &mut res);
                return finish(res, search);
            }
        }
        Err(AppError::Model(
            "网页搜索多次暂停仍未完成，请缩小问题后重试".into(),
        ))
    }
}
impl UpstreamFailure {
    async fn read(mut resp: reqwest::Response) -> Self {
        let mut f = Self {
            status: resp.status().as_u16(),
            quota: false,
            known_rate_limit: false,
            retry_after: retry_after(resp.headers(), std::time::SystemTime::now()),
        };
        let mut bytes = Vec::new();
        while let Ok(Some(c)) = resp.chunk().await {
            if bytes.len() + c.len() > 64 * 1024 {
                break;
            }
            bytes.extend_from_slice(&c);
        }
        if let Ok(v) = serde_json::from_slice::<Value>(&bytes) {
            f.observe(&v);
        }
        f
    }
    fn observe(&mut self, v: &Value) {
        const QUOTA: &str = "insufficient_quota,credit_balance_exhausted,organization_spend_limit_exceeded,project_spend_limit_exceeded,organization_usage_limit_exceeded,billing_hard_limit_reached,billing_not_active,quota_exceeded,insufficient_balance";
        for code in [
            &v["error"]["code"],
            &v["error"]["type"],
            &v["code"],
            &v["type"],
        ]
        .into_iter()
        .filter_map(Value::as_str)
        {
            let c = code.to_ascii_lowercase();
            self.quota |= QUOTA.split(',').any(|k| k == c);
            self.known_rate_limit |= matches!(
                c.as_str(),
                "rate_limit_exceeded" | "rate_limit_error" | "slow_down"
            );
        }
    }
    fn retryable(&self) -> bool {
        !self.quota && matches!(self.status, 429 | 503)
    }
    fn error(&self, proto: &str, attempts: usize) -> AppError {
        let msg = if self.quota {
            format!("{proto} 模型服务的余额、额度或消费上限不足（HTTP {}）。请在模型服务商账户中检查余额、API 额度及项目/组织限额；自动重试无法恢复额度。", self.status)
        } else if self.status == 429 {
            let why = if self.known_rate_limit {
                "模型服务请求或 token 频率受限"
            } else {
                "模型服务拒绝请求，可能是限流或额度限制"
            };
            let wait = self
                .retry_after
                .map(|d| {
                    format!(
                        "服务要求至少等待 {} 秒。",
                        d.as_secs() + u64::from(d.subsec_nanos() > 0)
                    )
                })
                .unwrap_or_default();
            format!("{proto} {why}（HTTP 429，已请求 {attempts} 次）。{wait}请稍后再试；也可在问答预设中减少联网查找，或检查服务商 API 额度与限额。")
        } else {
            match self.status {
                503 => format!("{proto} 模型服务暂时繁忙（HTTP 503，已请求 {attempts} 次），请稍后重试。"),
                401 | 403 => format!("{proto} 鉴权或权限被拒绝（HTTP {}），请检查 API Key 及该密钥对所选模型的访问权限", self.status),
                404 => format!("{proto} 未找到目标模型或接口路径（HTTP 404），请检查模型名称与 API Base URL"),
                400 => format!("{proto} 拒绝请求（HTTP 400），请检查模型名称、协议类型及网页搜索支持"),
                s => format!("{proto} 服务返回 HTTP {s}，请检查协议、模型、密钥和网页搜索权限"),
            }
        };
        if self.status == 429 {
            AppError::RateLimit(msg)
        } else {
            AppError::Model(msg)
        }
    }
}
fn retry_after(
    headers: &reqwest::header::HeaderMap,
    now: std::time::SystemTime,
) -> Option<Duration> {
    let v = headers
        .get(reqwest::header::RETRY_AFTER)?
        .to_str()
        .ok()?
        .trim();
    if let Ok(sec) = v.parse::<f64>() {
        return (sec.is_finite() && sec >= 0.0)
            .then(|| Duration::try_from_secs_f64(sec).unwrap_or(Duration::MAX));
    }
    httpdate::parse_http_date(v)
        .ok()
        .map(|d| d.duration_since(now).unwrap_or_default())
}
fn event_error(v: &Value, proto: &str, attempts: usize) -> AppError {
    let mut f = UpstreamFailure {
        status: 502,
        quota: false,
        known_rate_limit: false,
        retry_after: None,
    };
    f.observe(v);
    f.observe(&v["response"]);
    if f.quota || f.known_rate_limit {
        f.status = 429;
        f.error(proto, attempts)
    } else {
        AppError::Model("模型服务返回错误或未完成输出，请重试或缩小问题".into())
    }
}
fn add_usage(total: &mut Option<u64>, next: Option<u64>) {
    if let Some(n) = next {
        *total = Some(total.unwrap_or(0).saturating_add(n));
    }
}
fn finish(res: SearchCompletion, search: bool) -> AppResult<SearchCompletion> {
    reject!(
        res.content.trim().is_empty() && !search,
        Model,
        "模型没有返回有效内容"
    );
    Ok(res)
}
fn push_source(res: &mut SearchCompletion, url: &str, title: &str, claim: String, original: bool) {
    if !is_safe_http_url(url)
        || claim.trim().is_empty()
        || res.sources.iter().any(|s| s.url == url && s.claim == claim)
    {
        return;
    }
    res.sources.push(SearchSource {
        url: url.into(),
        title: title.into(),
        claim,
        original,
    });
}
fn parse_openai(v: &Value, res: &mut SearchCompletion) {
    for item in v["output"].as_array().into_iter().flatten() {
        if item["type"] == "web_search_call" {
            if item["status"] == "completed" {
                res.search_calls += 1;
            } else {
                res.warnings.push("部分网页搜索未完成".into());
            }
        }
        if item["type"] != "message" {
            continue;
        }
        for blk in item["content"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|b| b["type"] == "output_text")
        {
            let text = blk["text"].as_str().unwrap_or_default();
            res.content.push_str(text);
            res.content.push('\n');
            for ann in blk["annotations"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|a| a["type"] == "url_citation")
            {
                let s = ann["start_index"].as_u64().unwrap_or(0) as usize;
                let e = ann["end_index"].as_u64().unwrap_or(s as u64) as usize;
                push_source(
                    res,
                    ann["url"].as_str().unwrap_or_default(),
                    ann["title"].as_str().unwrap_or_default(),
                    citation_claim(text, s, e),
                    false,
                );
            }
        }
    }
}
fn parse_anthropic(v: &Value, res: &mut SearchCompletion) {
    for blk in v["content"].as_array().into_iter().flatten() {
        if blk["type"] == "web_search_tool_result" {
            if blk["content"]["type"] == "web_search_tool_result_error" {
                res.warnings.push(format!(
                    "网页搜索未完成：{}",
                    blk["content"]["error_code"].as_str().unwrap_or("unknown")
                ));
            } else {
                res.search_calls += 1;
            }
        }
        if blk["type"] != "text" {
            continue;
        }
        res.content
            .push_str(blk["text"].as_str().unwrap_or_default());
        res.content.push('\n');
        for c in blk["citations"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|c| c["type"] == "web_search_result_location")
        {
            push_source(
                res,
                c["url"].as_str().unwrap_or_default(),
                c["title"].as_str().unwrap_or_default(),
                c["cited_text"].as_str().unwrap_or_default().into(),
                true,
            );
        }
    }
}
#[async_trait]
impl ModelProvider for NativeModelProvider {
    async fn complete(&self, messages: Vec<ChatMessage>) -> AppResult<ModelCompletion> {
        let r = self.generate(messages, false).await?;
        Ok(ModelCompletion { content: r.content })
    }
    async fn search(&self, messages: Vec<ChatMessage>) -> AppResult<SearchCompletion> {
        self.generate(messages, true).await
    }
    fn model_name(&self) -> &str {
        &self.model
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use axum::{extract::State, http::HeaderMap, routing::post, Json, Router};
    use std::{
        collections::VecDeque,
        sync::{Arc, Mutex},
    };

    type HttpReply = (u16, Option<String>, String, &'static str);
    async fn rejection_fixture(
        protocol: &str,
        replies: Vec<HttpReply>,
    ) -> (
        NativeModelProvider,
        Arc<Mutex<Vec<Value>>>,
        tokio::task::JoinHandle<()>,
    ) {
        let requests = Arc::new(Mutex::new(Vec::new()));
        let captured = requests.clone();
        let replies = Arc::new(Mutex::new(VecDeque::from(replies)));
        let app = Router::new().route(
            "/v1/{*path}",
            post(move |Json(body): Json<Value>| {
                let captured = captured.clone();
                let replies = replies.clone();
                async move {
                    captured.lock().unwrap().push(body);
                    let (status, retry, body, content_type) = replies
                        .lock()
                        .unwrap()
                        .pop_front()
                        .expect("unexpected retry");
                    let mut builder = axum::response::Response::builder()
                        .status(status)
                        .header("content-type", content_type);
                    if let Some(retry) = retry {
                        builder = builder.header("retry-after", retry);
                    }
                    builder.body(axum::body::Body::from(body)).unwrap()
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let provider = NativeModelProvider::new(
            protocol.parse().unwrap(),
            format!("http://{address}/v1"),
            "gpt-6.1-sol".into(),
            "fixture-key".into(),
        )
        .unwrap();
        (provider, requests, server)
    }
    fn rejection(status: u16, code: &str, after: &str) -> HttpReply {
        (
            status,
            Some(after.into()),
            json!({"error":{"code":code,"message":"sk-private-secret original private prompt"}})
                .to_string(),
            "application/json",
        )
    }
    fn successful_reply() -> HttpReply {
        (200, None, openai_reply().to_string(), "application/json")
    }

    fn disconnected_provider() -> (NativeModelProvider, std::net::SocketAddr) {
        let reservation = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = reservation.local_addr().unwrap();
        let mut provider = NativeModelProvider::new(
            ModelProviderKind::OpenaiResponses,
            format!("http://{address}/v1"),
            "fixture-model".into(),
            "fixture-private-key".into(),
        )
        .unwrap();
        provider.client = Client::builder()
            .no_proxy()
            .connect_timeout(std::time::Duration::from_millis(100))
            .timeout(std::time::Duration::from_secs(2))
            .build()
            .unwrap();
        drop(reservation);
        (provider, address)
    }

    #[tokio::test]
    async fn connection_refusal_recovers_without_replaying_output() {
        let (provider, address) = disconnected_provider();
        let pending = tokio::spawn(async move { provider.generate(messages(), false).await });
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        let listener = tokio::net::TcpListener::bind(address).await.unwrap();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let captured = requests.clone();
        let app = Router::new().route(
            "/v1/responses",
            post(move |Json(request): Json<Value>| {
                captured.lock().unwrap().push(request);
                async move {
                    Json(json!({
                        "status": "completed",
                        "output": [{"type": "message", "content": [{"type": "output_text", "text": "恢复后的唯一回复"}]}]
                    }))
                }
            }),
        );
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let result = tokio::time::timeout(std::time::Duration::from_secs(6), pending)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(result.content.trim(), "恢复后的唯一回复");
        assert_eq!(result.api_calls, 2);
        assert_eq!(requests.lock().unwrap().len(), 1);
        server.abort();
    }

    #[tokio::test]
    async fn repeated_connection_refusal_stops_after_two_retries_without_echoing_endpoint() {
        let (provider, address) = disconnected_provider();
        let error = tokio::time::timeout(
            std::time::Duration::from_secs(15),
            provider.complete(messages()),
        )
        .await
        .expect("connection retries must be bounded")
        .unwrap_err()
        .to_string();
        assert!(error.contains("连接无法建立") && error.contains("已尝试 3 次"));
        assert!(!error.contains("fixture-private-key"));
        assert!(!error.contains(&address.to_string()));
    }

    #[tokio::test]
    async fn dropping_connection_backoff_prevents_a_later_request() {
        let (provider, address) = disconnected_provider();
        let pending = tokio::spawn(async move { provider.complete(messages()).await });
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        pending.abort();
        assert!(pending.await.unwrap_err().is_cancelled());
        let listener = tokio::net::TcpListener::bind(address).await.unwrap();
        assert!(
            tokio::time::timeout(std::time::Duration::from_secs(3), listener.accept())
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn response_timeout_after_the_request_body_never_replays_generation() {
        let (mut provider, address) = disconnected_provider();
        provider.client = Client::builder()
            .no_proxy()
            .timeout(std::time::Duration::from_millis(500))
            .build()
            .unwrap();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let captured = requests.clone();
        let app = Router::new().route(
            "/v1/responses",
            post(move |Json(body): Json<Value>| {
                captured.lock().unwrap().push(body);
                async { std::future::pending::<Json<Value>>().await }
            }),
        );
        let listener = tokio::net::TcpListener::bind(address).await.unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let error = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            provider.complete(messages()),
        )
        .await
        .expect("a response timeout must not enter connection backoff")
        .unwrap_err();
        assert!(
            matches!(error, AppError::Network(ref error) if error.is_timeout() && !error.is_connect())
        );
        assert_eq!(requests.lock().unwrap().len(), 1);
        server.abort();
    }

    #[tokio::test]
    async fn temporary_limit_recovers_for_search_and_tracks_every_attempt() {
        let (provider, requests, server) = rejection_fixture(
            "openai-responses",
            vec![
                rejection(429, "rate_limit_exceeded", "0"),
                rejection(503, "server_is_overloaded", "0"),
                successful_reply(),
            ],
        )
        .await;
        let result = provider.search(messages()).await.unwrap();
        assert_eq!(result.api_calls, 3);
        assert!(!result.sources.is_empty());
        let requests = requests.lock().unwrap();
        assert_eq!(requests.len(), 3);
        assert!(requests.windows(2).all(|r| r[0] == r[1]));
        assert!(requests[0]["tools"].is_array());
        server.abort();
    }

    #[tokio::test]
    async fn quota_billing_and_auth_failures_are_not_retried_or_echoed() {
        for (status, code) in [
            (429, "insufficient_quota"),
            (429, "credit_balance_exhausted"),
            (429, "project_spend_limit_exceeded"),
            (429, "organization_usage_limit_exceeded"),
            (401, "invalid_api_key"),
            (403, "certificate_invalid"),
            (400, "invalid_client_certificate"),
        ] {
            let (provider, requests, server) =
                rejection_fixture("openai-responses", vec![rejection(status, code, "0")]).await;
            let error = provider.complete(messages()).await.unwrap_err().to_string();
            assert!(!error.contains("sk-private-secret"));
            assert!(!error.contains("original private prompt"));
            if status == 429 {
                assert!(error.contains("余额、额度或消费上限"));
            }
            assert_eq!(requests.lock().unwrap().len(), 1);
            server.abort();
        }
    }

    #[tokio::test]
    async fn retries_are_bounded_and_long_server_delay_is_not_shortened() {
        let (provider, requests, server) = rejection_fixture(
            "openai-responses",
            vec![
                rejection(429, "rate_limit_exceeded", "0"),
                rejection(429, "rate_limit_exceeded", "0"),
                rejection(429, "rate_limit_exceeded", "0"),
            ],
        )
        .await;
        let error = provider.complete(messages()).await.unwrap_err().to_string();
        assert!(error.contains("已请求 3 次"));
        assert_eq!(requests.lock().unwrap().len(), 3);
        server.abort();
        let (provider, requests, server) = rejection_fixture(
            "openai-responses",
            vec![rejection(429, "rate_limit_exceeded", "120")],
        )
        .await;
        let error = provider.complete(messages()).await.unwrap_err().to_string();
        assert!(error.contains("至少等待 120 秒"));
        assert_eq!(requests.lock().unwrap().len(), 1);
        server.abort();
    }

    #[tokio::test]
    async fn dropping_execution_cancels_backoff_before_another_request() {
        let (provider, requests, server) = rejection_fixture(
            "openai-responses",
            vec![rejection(429, "rate_limit_exceeded", "5")],
        )
        .await;
        let pending = tokio::spawn(async move { provider.complete(messages()).await });
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        pending.abort();
        assert!(pending.await.unwrap_err().is_cancelled());
        assert_eq!(requests.lock().unwrap().len(), 1);
        server.abort();
    }

    #[test]
    fn parses_retry_after_seconds_http_dates_and_invalid_values() {
        let now = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000);
        let mut headers = reqwest::header::HeaderMap::new();
        for (input, expected) in [
            ("0".to_string(), Some(std::time::Duration::ZERO)),
            ("1.5".into(), Some(std::time::Duration::from_millis(1500))),
            (
                httpdate::fmt_http_date(now + std::time::Duration::from_secs(10)),
                Some(std::time::Duration::from_secs(10)),
            ),
            ("invalid".into(), None),
            ("NaN".into(), None),
            ("-1".into(), None),
            ("1e100".into(), Some(std::time::Duration::MAX)),
        ] {
            headers.insert("retry-after", input.parse().unwrap());
            assert_eq!(retry_after(&headers, now), expected);
        }
        let mut failure = UpstreamFailure {
            status: 429,
            quota: false,
            known_rate_limit: false,
            retry_after: None,
        };
        failure
            .observe(&json!({"error":{"type":"insufficient_quota","code":"unknown_gateway_code"}}));
        assert!(!failure.retryable());
        assert!(failure
            .error("openai-responses", 1)
            .to_string()
            .contains("额度"));
    }

    #[derive(Default)]
    struct MockState {
        replies: Mutex<VecDeque<Value>>,
        requests: Mutex<Vec<(HeaderMap, Value)>>,
    }
    async fn respond(
        State(state): State<Arc<MockState>>,
        headers: HeaderMap,
        Json(body): Json<Value>,
    ) -> Json<Value> {
        state.requests.lock().unwrap().push((headers, body));
        Json(
            state
                .replies
                .lock()
                .unwrap()
                .pop_front()
                .expect("unexpected extra API call"),
        )
    }
    async fn mock(
        protocol: &str,
        replies: Vec<Value>,
    ) -> (
        NativeModelProvider,
        Arc<MockState>,
        tokio::task::JoinHandle<()>,
    ) {
        let state = Arc::new(MockState {
            replies: Mutex::new(replies.into()),
            ..Default::default()
        });
        let app = Router::new()
            .route(
                if protocol == "anthropic" {
                    "/v1/messages"
                } else if protocol == "openai-chat" {
                    "/custom/v1/chat/completions"
                } else {
                    "/v1/responses"
                },
                post(respond),
            )
            .with_state(state.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let provider = NativeModelProvider::new(
            protocol.parse().unwrap(),
            format!(
                "http://{address}{}/",
                if protocol == "openai-chat" {
                    "/custom/v1"
                } else {
                    "/v1"
                }
            ),
            "test-model".into(),
            "test-key".into(),
        )
        .unwrap();
        (provider, state, server)
    }
    fn messages() -> Vec<ChatMessage> {
        vec![ChatMessage::system("policy"), ChatMessage::user("research")]
    }
    fn openai_reply() -> Value {
        json!({"status":"completed","output":[
            {"type":"web_search_call","status":"completed"},
            {"type":"message","content":[{"type":"output_text","text":"利率为2%。[来源]","annotations":[{"type":"url_citation","start_index":6,"end_index":10,"url":"https://example.com/rate","title":"Rate"}]}]}
        ],"usage":{"input_tokens":12,"output_tokens":4}})
    }
    #[tokio::test]
    async fn chat_completions_uses_custom_endpoint_messages_auth_and_usage() {
        let (provider, state, server) = mock("openai-chat", vec![json!({
            "choices":[{"message":{"role":"assistant","content":"第三方回复"},"finish_reason":"stop"}],
            "usage":{"prompt_tokens":15,"completion_tokens":6}
        })]).await;
        let result = provider.generate(messages(), false).await.unwrap();
        assert_eq!(result.content, "第三方回复");
        assert_eq!(result.usage.input_tokens, Some(15));
        assert_eq!(result.usage.output_tokens, Some(6));
        assert_eq!(provider.protocol.as_str(), "openai-chat");
        assert!(provider
            .search(messages())
            .await
            .unwrap_err()
            .to_string()
            .contains("不支持原生网页搜索"));
        server.abort();
        let requests = state.requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].0["authorization"], "Bearer test-key");
        assert_eq!(requests[0].1["model"], "test-model");
        assert_eq!(requests[0].1["messages"][0]["role"], "system");
        assert_eq!(requests[0].1["messages"][1]["content"], "research");
        assert_eq!(requests[0].1["stream"], false);
        assert!(requests[0].1.get("input").is_none());
        assert!(requests[0].1.get("tools").is_none());
    }

    #[tokio::test]
    async fn chat_completions_rejects_truncated_empty_and_error_outputs() {
        for reply in [
            json!({"choices":[{"message":{"content":"partial"},"finish_reason":"length"}]}),
            json!({"choices":[{"message":{"content":""},"finish_reason":"stop"}]}),
            json!({"error":{"message":"secret upstream details"}}),
        ] {
            let (provider, _, server) = mock("openai-chat", vec![reply]).await;
            let error = provider.complete(messages()).await.unwrap_err().to_string();
            assert!(!error.contains("secret upstream details"));
            server.abort();
        }
    }
    #[tokio::test]
    async fn responses_uses_native_search_auth_and_annotations() {
        let (provider, state, server) =
            mock("openai-responses", vec![openai_reply(), openai_reply()]).await;
        let result = provider.search(messages()).await.unwrap();
        assert_eq!(result.sources.len(), 1);
        assert_eq!(result.sources[0].claim, "利率为2%。");
        assert!(!result.sources[0].original);
        assert_eq!(result.search_calls, 1);
        assert_eq!(result.usage.input_tokens, Some(12));
        provider.complete(messages()).await.unwrap();
        server.abort();
        let requests = state.requests.lock().unwrap();
        assert_eq!(requests[0].0["authorization"], "Bearer test-key");
        assert!(!requests[0].0.contains_key("x-api-key"));
        assert_eq!(requests[0].1["tools"][0]["type"], "web_search");
        assert_eq!(requests[0].1["store"], false);
        assert_eq!(requests[0].1["input"][0]["role"], "system");
        assert!(requests[0].1.get("messages").is_none());
        assert!(requests[1].1.get("tools").is_none());
    }
    #[tokio::test]
    async fn anthropic_preserves_paused_blocks_and_native_cited_text() {
        let blocks = json!([
            {"type":"server_tool_use","id":"tool1","name":"web_search","input":{"query":"rate"}},
            {"type":"web_search_tool_result","tool_use_id":"tool1","content":[{"type":"web_search_result","url":"https://example.com","encrypted_content":"opaque-unaltered"}]}
        ]);
        let (provider, state, server) = mock("anthropic", vec![
            json!({"content":blocks,"stop_reason":"pause_turn","usage":{"input_tokens":10,"output_tokens":2}}),
            json!({"content":[{"type":"text","text":"利率为2%。","citations":[{"type":"web_search_result_location","url":"https://example.com","title":"官方公告","cited_text":"政策利率为2%。","encrypted_index":"opaque-index"}]}],"stop_reason":"end_turn","usage":{"input_tokens":20,"output_tokens":3}}),
        ]).await;
        let result = provider.search(messages()).await.unwrap();
        server.abort();
        assert_eq!(result.sources[0].claim, "政策利率为2%。");
        assert!(result.sources[0].original);
        assert_eq!(result.api_calls, 2);
        assert_eq!(result.usage.input_tokens, Some(30));
        assert_eq!(result.usage.output_tokens, Some(5));
        let requests = state.requests.lock().unwrap();
        assert_eq!(requests[0].0["x-api-key"], "test-key");
        assert_eq!(requests[0].0["anthropic-version"], "2023-06-01");
        assert!(!requests[0].0.contains_key("authorization"));
        assert_eq!(requests[0].1["system"], "policy");
        assert_eq!(requests[0].1["messages"].as_array().unwrap().len(), 1);
        assert_eq!(requests[0].1["tools"][0]["type"], "web_search_20250305");
        assert_eq!(requests[1].1["messages"][1]["content"], blocks);
    }
    #[tokio::test]
    async fn tool_errors_remain_visible_even_with_http_success() {
        let (provider, _, server) = mock("anthropic", vec![json!({"stop_reason":"end_turn","content":[{"type":"web_search_tool_result","content":{"type":"web_search_tool_result_error","error_code":"unavailable"}},{"type":"text","text":"无法搜索"}]})]).await;
        let result = provider.search(messages()).await.unwrap();
        server.abort();
        assert!(result.sources.is_empty());
        assert!(result.warnings[0].contains("unavailable"));
        assert_eq!(result.search_calls, 0);
    }
    #[tokio::test]
    async fn rejects_incomplete_outputs_and_bounds_paused_turns() {
        let (provider, _, server) = mock(
            "openai-responses",
            vec![json!({"status":"incomplete","output":[]})],
        )
        .await;
        assert!(provider.complete(messages()).await.is_err());
        server.abort();
        let (provider, state, server) = mock(
            "anthropic",
            vec![json!({"stop_reason":"pause_turn","content":[]}); 3],
        )
        .await;
        assert!(provider.search(messages()).await.is_err());
        server.abort();
        assert_eq!(state.requests.lock().unwrap().len(), 3);
    }
    #[test]
    fn ignores_model_written_links_and_unsafe_native_urls() {
        let mut result = SearchCompletion::default();
        parse_openai(
            &json!({"output":[{"type":"message","content":[{"type":"output_text","text":"https://example.com"}]}]}),
            &mut result,
        );
        assert!(result.sources.is_empty());
        push_source(
            &mut result,
            "javascript:alert(1)",
            "unsafe",
            "quote".into(),
            true,
        );
        assert!(result.sources.is_empty());
    }
}
