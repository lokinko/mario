//! Local ChatGPT-plan provider. OAuth credentials never cross the Mario bridge.
use super::provider::{ChatMessage, SearchCompletion, SearchSource};
use super::streaming::{citation_claim, is_safe_http_url, DeltaCallback, SseDecoder};
use crate::error::{AppError, AppResult};
use crate::models::connection::CodexModel;
use crate::models::inference::{CodexFailure, MODEL_CALL_TIMEOUT};
use reqwest::{Client, Response};
use serde_json::{json, Value};
use std::time::Duration;
const MODELS_URL: &str = "https://api.openai.com/v1/models";
const RESPONSES_URL: &str = "https://api.openai.com/v1/responses";
const MAX_EVENT: usize = 4 * 1024 * 1024;
const MAX_OUTPUT: usize = 2 * 1024 * 1024;
const MAX_WIRE: usize = 32 * 1024 * 1024;
const MAX_EVENTS: usize = 20_000;
const MAX_SOURCES: usize = 100;
const INVALID_MSG: &str = "ChatGPT 返回了无效或超出大小限制的数据，已停止本次调用";
st! { pub struct ChatGptProvider { model: String, account: String, session: String } }
impl ChatGptProvider {
    pub fn new(model: String, account: String, session: String) -> Self {
        Self {
            model,
            account,
            session,
        }
    }
    pub async fn models(account: &str, session: &str) -> AppResult<Vec<CodexModel>> {
        tokio::time::timeout(MODEL_CALL_TIMEOUT, async {
            let token = crate::chatgpt_auth::access_token(account, session).await?;
            let resp = client()?
                .get(MODELS_URL)
                .bearer_auth(token)
                .send()
                .await
                .map_err(network_error)?;
            let status = resp.status().as_u16();
            if !resp.status().is_success() {
                return Err(http_error(resp, status).await);
            }
            let bytes = read_bounded(resp, MAX_EVENT).await?;
            let value = serde_json::from_slice(&bytes).map_err(|_| invalid_response())?;
            parse_models(&value)
        })
        .await
        .map_err(|_| AppError::Codex(CodexFailure::Timeout))?
    }
    pub async fn generate(
        &self,
        messages: Vec<ChatMessage>,
        search: bool,
        on_delta: Option<DeltaCallback>,
    ) -> AppResult<SearchCompletion> {
        tokio::time::timeout(MODEL_CALL_TIMEOUT, async {
            let body = request_body(&self.model, messages, search)?;
            let token = crate::chatgpt_auth::access_token(&self.account, &self.session).await?;
            let mut resp = client()?
                .post(RESPONSES_URL)
                .bearer_auth(token)
                .header(reqwest::header::ACCEPT, "text/event-stream")
                .json(&body)
                .send()
                .await
                .map_err(network_error)?;
            let status = resp.status().as_u16();
            if !resp.status().is_success() {
                return Err(http_error(resp, status).await);
            }
            let mut dec = SseDecoder::with_limits(MAX_EVENT, MAX_WIRE, MAX_EVENTS, INVALID_MSG);
            let mut turn = Turn {
                search,
                draft_bytes: 0,
                finished: false,
            };
            while let Some(bytes) = resp.chunk().await.map_err(network_error)? {
                for data in dec.feed(&bytes)? {
                    if let Some(res) = turn.event(&data, on_delta.as_deref())? {
                        return Ok(res);
                    }
                }
            }
            Err(AppError::Codex(CodexFailure::Disconnected))
        })
        .await
        .map_err(|_| AppError::Codex(CodexFailure::Timeout))?
    }
}
fn client() -> AppResult<Client> {
    static C: std::sync::LazyLock<Option<Client>> = std::sync::LazyLock::new(|| {
        Client::builder()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .connect_timeout(Duration::from_secs(10))
            .timeout(MODEL_CALL_TIMEOUT)
            .build()
            .ok()
    });
    C.clone().ok_or(AppError::Codex(CodexFailure::Unavailable))
}
fn request_body(model: &str, messages: Vec<ChatMessage>, search: bool) -> AppResult<Value> {
    reject!(
        model.trim().is_empty() || model.len() > 200,
        "请选择有效的 ChatGPT 模型"
    );
    let (mut inst, mut input) = (Vec::new(), Vec::new());
    for m in messages {
        match m.role.as_str() {
            "system" => inst.push(m.content),
            "user" | "developer" => input.push(json!({"role": m.role, "content": m.content})),
            _ => {
                return Err(AppError::Validation(
                    "ChatGPT 请求包含不支持的消息角色".into(),
                ))
            }
        }
    }
    reject!(input.is_empty(), "ChatGPT 请求缺少问答输入");
    let mut body = json!({"model": model, "input": input, "store": false, "stream": true, "instructions": inst.join("\n\n")});
    if search {
        body["tools"] = json!([{"type": "web_search"}]);
    }
    Ok(body)
}
fn parse_models(value: &Value) -> AppResult<Vec<CodexModel>> {
    let entries = value["models"].as_array().ok_or_else(invalid_response)?;
    let mut models = Vec::<CodexModel>::new();
    for e in entries.iter().filter(|e| e["visibility"] == "list") {
        let m = e["slug"].as_str().ok_or_else(invalid_response)?;
        let dn = e["display_name"].as_str().ok_or_else(invalid_response)?;
        if m.trim().is_empty()
            || m.len() > 200
            || dn.trim().is_empty()
            || dn.len() > 800
            || models.len() >= 100
        {
            return Err(invalid_response());
        }
        if models.iter().any(|x| x.model == m) {
            continue;
        }
        models.push(CodexModel {
            model: m.into(),
            display_name: dn.into(),
            description: e["description"]
                .as_str()
                .map(|t| t.trim().chars().take(800).collect())
                .unwrap_or_default(),
            is_default: models.is_empty(),
        });
    }
    reject!(
        models.is_empty(),
        Model,
        "当前 ChatGPT 授权没有可用的模型，请检查订阅与工作区权限"
    );
    Ok(models)
}
async fn read_bounded(mut resp: Response, limit: usize) -> AppResult<Vec<u8>> {
    let mut bytes = Vec::new();
    while let Some(c) = resp.chunk().await.map_err(network_error)? {
        if c.len() > limit.saturating_sub(bytes.len()) {
            return Err(invalid_response());
        }
        bytes.extend_from_slice(&c);
    }
    Ok(bytes)
}
async fn http_error(resp: Response, status: u16) -> AppError {
    let v = read_bounded(resp, 64 * 1024)
        .await
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    AppError::Codex(classify_failure(
        v.as_ref().unwrap_or(&Value::Null),
        Some(status),
    ))
}
fn network_error(e: reqwest::Error) -> AppError {
    AppError::Codex(if e.is_timeout() {
        CodexFailure::Timeout
    } else if e.is_connect() {
        CodexFailure::Unavailable
    } else {
        CodexFailure::Disconnected
    })
}
fn classify_failure(v: &Value, status: Option<u16>) -> CodexFailure {
    for code in [
        &v["response"]["error"]["code"],
        &v["error"]["code"],
        &v["code"],
        &v["response"]["error"]["type"],
        &v["error"]["type"],
    ]
    .into_iter()
    .filter_map(Value::as_str)
    {
        match code {
            "subscription_sharing_usage_limit_exceeded" | "insufficient_quota" => {
                return CodexFailure::UsageLimit
            }
            "subscription_sharing_invalid_user"
            | "invalid_api_key"
            | "invalid_token"
            | "token_expired"
            | "authentication_error" => return CodexFailure::Unauthorized,
            "subscription_sharing_usage_unavailable"
            | "subscription_sharing_user_unavailable"
            | "server_error" => return CodexFailure::Unavailable,
            "rate_limit_exceeded" | "rate_limit_error" | "server_overloaded" => {
                return CodexFailure::Busy
            }
            "context_length_exceeded" | "context_window_exceeded" => {
                return CodexFailure::ContextLimit
            }
            "subscription_sharing_user_not_eligible"
            | "subscription_sharing_unsupported_capability"
            | "subscription_sharing_route_not_supported"
            | "chatpass_v2_scope_not_authorized"
            | "chatpass_v2_invalid_authorization_context"
            | "invalid_request_error"
            | "model_not_found"
            | "permission_denied"
            | "content_policy_violation" => return CodexFailure::Rejected,
            _ => {}
        }
    }
    match status {
        Some(401) => CodexFailure::Unauthorized,
        Some(429) => CodexFailure::Busy,
        Some(408 | 504) => CodexFailure::Timeout,
        Some(500..=599) => CodexFailure::Unavailable,
        Some(300..=499) => CodexFailure::Rejected,
        _ => CodexFailure::Other,
    }
}
fn invalid_response() -> AppError {
    AppError::Model(INVALID_MSG.into())
}
st! { struct Turn { search: bool, draft_bytes: usize, finished: bool } }
impl Turn {
    fn event(
        &mut self,
        data: &str,
        on_delta: Option<&(dyn Fn(&str) + Send + Sync)>,
    ) -> AppResult<Option<SearchCompletion>> {
        if self.finished || data == "[DONE]" {
            return Err(AppError::Codex(CodexFailure::Disconnected));
        }
        let ev: Value = serde_json::from_str(data).map_err(|_| invalid_response())?;
        if ev.get("error").is_some_and(|e| !e.is_null())
            || matches!(ev["type"].as_str(), Some("error" | "response.failed"))
        {
            return Err(AppError::Codex(classify_failure(&ev, None)));
        }
        let kind = ev["type"].as_str().ok_or_else(invalid_response)?;
        match kind {
            "response.incomplete" => return Err(AppError::Codex(CodexFailure::Other)),
            "response.output_text.delta" => {
                let d = ev["delta"].as_str().ok_or_else(invalid_response)?;
                self.draft_bytes = self.draft_bytes.saturating_add(d.len());
                if self.draft_bytes > MAX_OUTPUT {
                    return Err(invalid_response());
                }
                if let Some(cb) = on_delta {
                    cb(d);
                }
            }
            "response.refusal.delta" | "response.refusal.done" => {
                return Err(AppError::Codex(CodexFailure::Rejected))
            }
            "response.output_item.added" | "response.output_item.done" => {
                validate_item(&ev["item"], self.search)?
            }
            "response.completed" => {
                self.finished = true;
                return parse_completed(&ev["response"], self.search).map(Some);
            }
            _ if kind.starts_with("response.web_search_call.") && !self.search => {
                return Err(AppError::Codex(CodexFailure::Rejected))
            }
            _ => {}
        }
        Ok(None)
    }
}
fn validate_item(item: &Value, search: bool) -> AppResult<()> {
    match item["type"].as_str() {
        Some("message" | "reasoning") => Ok(()),
        Some("web_search_call") if search => Ok(()),
        _ => Err(AppError::Codex(CodexFailure::Rejected)),
    }
}
fn parse_completed(resp: &Value, search: bool) -> AppResult<SearchCompletion> {
    if resp["status"] != "completed" || resp.get("error").is_some_and(|e| !e.is_null()) {
        return Err(AppError::Codex(classify_failure(
            &json!({"response": resp}),
            None,
        )));
    }
    let output = resp["output"].as_array().ok_or_else(invalid_response)?;
    let mut res = SearchCompletion {
        api_calls: 1,
        ..Default::default()
    };
    let mut cites = 0;
    for item in output {
        validate_item(item, search)?;
        match item["type"].as_str() {
            Some("web_search_call") if item["status"] == "completed" => res.search_calls += 1,
            Some("web_search_call") if res.warnings.is_empty() => {
                res.warnings.push("部分网页搜索未完成".into())
            }
            Some("message") => {
                if item["role"] != "assistant" || item["status"] != "completed" {
                    return Err(invalid_response());
                }
                for blk in item["content"].as_array().ok_or_else(invalid_response)? {
                    if blk["type"] == "refusal" {
                        return Err(AppError::Codex(CodexFailure::Rejected));
                    }
                    if blk["type"] != "output_text" {
                        return Err(invalid_response());
                    }
                    let text = blk["text"].as_str().ok_or_else(invalid_response)?;
                    if text.len() > MAX_OUTPUT.saturating_sub(res.content.len()) {
                        return Err(invalid_response());
                    }
                    res.content.push_str(text);
                    for ann in blk["annotations"].as_array().into_iter().flatten() {
                        if ann["type"] != "url_citation" {
                            continue;
                        }
                        if !search {
                            return Err(AppError::Codex(CodexFailure::Rejected));
                        }
                        cites += 1;
                        if cites > MAX_SOURCES {
                            return Err(invalid_response());
                        }
                        let url = ann["url"].as_str().unwrap_or_default();
                        if !is_safe_http_url(url) {
                            continue;
                        }
                        let s = ann["start_index"]
                            .as_u64()
                            .unwrap_or(0)
                            .min(MAX_OUTPUT as u64) as usize;
                        let e = ann["end_index"]
                            .as_u64()
                            .unwrap_or(s as u64)
                            .min(MAX_OUTPUT as u64) as usize;
                        let claim = citation_claim(text, s, e);
                        if !claim.is_empty()
                            && !res.sources.iter().any(|x| x.url == url && x.claim == claim)
                        {
                            res.sources.push(SearchSource {
                                url: url.into(),
                                title: ann["title"]
                                    .as_str()
                                    .unwrap_or_default()
                                    .chars()
                                    .take(400)
                                    .collect(),
                                claim,
                                original: false,
                            });
                        }
                    }
                }
            }
            _ => {}
        }
    }
    if res.content.trim().is_empty() {
        return Err(invalid_response());
    }
    res.usage.input_tokens = resp["usage"]["input_tokens"].as_u64();
    res.usage.output_tokens = resp["usage"]["output_tokens"].as_u64();
    Ok(res)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chatgpt_sse_parses_deltas_completed_and_errors() {
        let mut p = SseDecoder::with_limits(MAX_EVENT, MAX_WIRE, MAX_EVENTS, INVALID_MSG);
        let mut s = Turn {
            search: false,
            draft_bytes: 0,
            finished: false,
        };
        let out = std::sync::Mutex::new(String::new());
        let chunk = br#"data: {"type":"response.output_text.delta","delta":"hello"}

data: {"type":"response.completed","response":{"status":"completed","output":[{"type":"message","role":"assistant","status":"completed","content":[{"type":"output_text","text":"hello"}]}],"usage":{"input_tokens":5,"output_tokens":2}}}

"#;
        for ev in p.feed(chunk).unwrap() {
            s.event(&ev, Some(&|d| out.lock().unwrap().push_str(d)))
                .unwrap();
        }
        assert_eq!(*out.lock().unwrap(), "hello");
        assert!(s.finished);
        assert_eq!(
            classify_failure(&json!({"error":{"code":"insufficient_quota"}}), Some(429)),
            CodexFailure::UsageLimit
        );
    }
}
