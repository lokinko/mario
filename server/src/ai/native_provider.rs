use super::provider::SearchSource;
use super::provider::{ChatMessage, ModelCompletion, ModelProvider, ModelUsage, SearchCompletion};
use super::streaming::{citation_claim, is_safe_http_url, DeltaCallback, SseDecoder};
use crate::error::{AppError, AppResult};
use crate::models::provider::ModelProviderKind;
use async_trait::async_trait;
use reqwest::Client;
use serde_json::{json, Value};
use std::time::Duration;
st! {
    pub struct NativeModelProvider { client: Client, protocol: ModelProviderKind, base_url: String, model: String, api_key: String, events: Option<crate::ports::analysis::EventSender> }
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
            events: None,
        })
    }
    pub(crate) fn with_events(
        mut self,
        events: Option<crate::ports::analysis::EventSender>,
    ) -> Self {
        self.events = events;
        self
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
            let (why, delay, fail_err) = match res {
                Ok(r) if r.status().is_success() => {
                    if attempt > 0 {
                        super::streaming::status(&self.events, "模型服务已恢复，正在继续处理…");
                    }
                    return Ok((r, attempt + 1));
                }
                Ok(r) => {
                    let f = UpstreamFailure::read(r).await;
                    if !f.retryable() || attempt == 2 {
                        return Err(f.error(self.protocol.as_str(), attempt + 1));
                    }
                    let d = f
                        .retry_after
                        .unwrap_or(Duration::from_secs(2_u64 << attempt))
                        + Duration::from_millis(rand::random::<u64>() % 251);
                    (
                        if f.status == 429 {
                            "模型服务暂时限流"
                        } else {
                            "模型服务暂时繁忙"
                        },
                        d,
                        f.error(self.protocol.as_str(), attempt + 1),
                    )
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
                    ("模型服务连接暂时失败", d, err)
                }
                Err(e) => return Err(e.into()),
            };
            if delay > Duration::from_secs(30) || started.elapsed().saturating_add(delay) > budget {
                return Err(fail_err);
            }
            super::streaming::status(
                &self.events,
                format!(
                    "{why}，等待约 {} 秒后自动重试（{}/2），可停止生成…",
                    delay.as_secs() + 1,
                    attempt + 1
                ),
            );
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
    async fn complete_stream(
        &self,
        messages: Vec<ChatMessage>,
        on_delta: DeltaCallback,
    ) -> AppResult<ModelCompletion> {
        tokio::time::timeout(Duration::from_secs(120), async {
            let (anth, chat) = (
                self.protocol == ModelProviderKind::Anthropic,
                self.protocol == ModelProviderKind::OpenaiChat,
            );
            let (mut resp, request_count) = self
                .send_request(&self.build_body(messages, false, true))
                .await?;
            let (mut dec, mut content, mut usage, mut stopped) = (
                SseDecoder::default(),
                String::new(),
                ModelUsage::default(),
                false,
            );
            let done = |ok: bool, c: String, u: ModelUsage| -> AppResult<ModelCompletion> {
                if ok && !c.trim().is_empty() {
                    Ok(ModelCompletion {
                        content: c,
                        usage: u,
                        request_count,
                    })
                } else {
                    Err(AppError::Model("模型流未正常完成".into()))
                }
            };
            while let Some(bytes) = resp.chunk().await? {
                for data in dec.feed(&bytes)? {
                    if data == "[DONE]" {
                        return done(chat && stopped, content, usage);
                    }
                    let ev: Value = serde_json::from_str(&data)
                        .map_err(|_| AppError::Model("模型流式事件无效".into()))?;
                    if ev.get("error").is_some_and(|e| !e.is_null())
                        || matches!(
                            ev["type"].as_str(),
                            Some("error" | "response.failed" | "response.incomplete")
                        )
                    {
                        return Err(event_error(&ev, self.protocol.as_str(), request_count));
                    }
                    let delta = if chat {
                        let ch = ev["choices"]
                            .as_array()
                            .and_then(|cs| cs.iter().find(|c| c["index"] == 0));
                        if let Some(r) = ch.and_then(|c| c["finish_reason"].as_str()) {
                            reject!(r != "stop", Model, "模型流式输出未完成，请重试或缩小问题");
                            stopped = true;
                        }
                        usage.input_tokens =
                            ev["usage"]["prompt_tokens"].as_u64().or(usage.input_tokens);
                        usage.output_tokens = ev["usage"]["completion_tokens"]
                            .as_u64()
                            .or(usage.output_tokens);
                        ch.and_then(|c| c["delta"]["content"].as_str())
                    } else if anth {
                        match ev["type"].as_str() {
                            Some("message_start") => {
                                usage.input_tokens =
                                    ev["message"]["usage"]["input_tokens"].as_u64();
                                usage.output_tokens =
                                    ev["message"]["usage"]["output_tokens"].as_u64();
                                None
                            }
                            Some("content_block_start")
                                if ev["content_block"]["type"] == "text" =>
                            {
                                ev["content_block"]["text"].as_str()
                            }
                            Some("content_block_delta") if ev["delta"]["type"] == "text_delta" => {
                                ev["delta"]["text"].as_str()
                            }
                            Some("message_delta") => {
                                usage.input_tokens =
                                    ev["usage"]["input_tokens"].as_u64().or(usage.input_tokens);
                                usage.output_tokens = ev["usage"]["output_tokens"]
                                    .as_u64()
                                    .or(usage.output_tokens);
                                if let Some(r) = ev["delta"]["stop_reason"].as_str() {
                                    reject!(
                                        !matches!(r, "end_turn" | "stop_sequence"),
                                        Model,
                                        "模型流式输出未完成，请重试或缩小问题"
                                    );
                                    stopped = true;
                                }
                                None
                            }
                            Some("message_stop") => return done(stopped, content, usage),
                            _ => None,
                        }
                    } else {
                        match ev["type"].as_str() {
                            Some("response.output_text.delta") => ev["delta"].as_str(),
                            Some("response.completed") => {
                                reject!(
                                    ev["response"]["status"] != "completed",
                                    Model,
                                    "模型流未正常完成"
                                );
                                let mut r = SearchCompletion::default();
                                parse_openai(&ev["response"], &mut r);
                                if !r.content.is_empty() {
                                    content = r.content;
                                }
                                usage.input_tokens =
                                    ev["response"]["usage"]["input_tokens"].as_u64();
                                usage.output_tokens =
                                    ev["response"]["usage"]["output_tokens"].as_u64();
                                reject!(content.trim().is_empty(), Model, "模型没有返回有效内容");
                                return Ok(ModelCompletion {
                                    content,
                                    usage,
                                    request_count,
                                });
                            }
                            _ => None,
                        }
                    };
                    if let Some(d) = delta {
                        reject!(content.len() + d.len() > 128_000, Model, "模型输出过大");
                        content.push_str(d);
                        on_delta(d);
                    }
                }
            }
            Err(AppError::Model("模型流连接中断，回答尚未完成".into()))
        })
        .await
        .map_err(|_| {
            AppError::Model("模型流式请求超时（含限流等待），请稍后重试或缩小问题".into())
        })?
    }
    async fn complete(&self, messages: Vec<ChatMessage>) -> AppResult<ModelCompletion> {
        let r = self.generate(messages, false).await?;
        Ok(ModelCompletion {
            content: r.content,
            usage: r.usage,
            request_count: r.api_calls.max(1),
        })
    }
    async fn search(&self, messages: Vec<ChatMessage>) -> AppResult<SearchCompletion> {
        self.generate(messages, true).await
    }
    fn provider_name(&self) -> &str {
        self.protocol.as_str()
    }
    fn model_name(&self) -> &str {
        &self.model
    }
}
