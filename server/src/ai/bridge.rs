//! Account-selected model relay. Only short-lived pairing secrets live here; OpenAI credentials never cross.
use super::provider::{ModelCompletion, SearchCompletion};
use super::{ChatMessage, ModelProvider};
use crate::models::connection::{BridgeMode, CodexBridgeStatus, CodexModel};
use crate::{AppError, AppResult};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tokio::sync::{mpsc, Mutex as AsyncMutex};
use tokio::time::Instant;
const PAIR_TTL: Duration = Duration::from_secs(600);
const SESSION_TTL: Duration = Duration::from_secs(12 * 3600);
const ONLINE_TTL: Duration = Duration::from_secs(35);
dto! {
    pub(crate) struct Job { pub id: String, pub model: String, #[serde(default)] pub messages: Vec<ChatMessage>, #[serde(default)] pub search: bool, #[serde(default, skip_serializing_if = "Option::is_none")] pub oauth_new_account: Option<bool> }
}
en! { #[derive(Serialize, Deserialize)] #[serde(tag = "type", rename_all = "camelCase")] pub(crate) enum Event { Delta { text: String, }, Complete { result: SearchCompletion, }, #[serde(rename = "oauthReady")] OAuthReady { url: String, }, Error, Heartbeat, Status { message: String, }, Failure { reason: crate::models::inference::CodexFailure, }, } }
st! {
    struct Active { id: String, events: mpsc::Sender<Event> }
    #[derive(Default)] struct State { closed: bool, runner: Option<String>, seen: Option<Instant>, model: Option<String>, models: Vec<CodexModel>, mode: Option<BridgeMode>, account_label: Option<String>, auth_required: bool, active: Option<Active> }
    pub(crate) struct Connection { token_hash: String, created: Instant, state: Mutex<State>, jobs: mpsc::Sender<Job>, receiver: AsyncMutex<mpsc::Receiver<Job>> }
}
fn registry() -> &'static Mutex<HashMap<String, Arc<Connection>>> {
    static R: OnceLock<Mutex<HashMap<String, Arc<Connection>>>> = OnceLock::new();
    R.get_or_init(Mutex::default)
}
fn hash(v: &str) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(v.as_bytes()))
}
fn offline() -> AppError {
    AppError::Model("本机模型 桥接未连接或已过期，请在设置中重新配对并启动本机桥接".into())
}
impl Connection {
    fn expired(&self, s: &State) -> bool {
        s.closed
            || self.created.elapsed() > SESSION_TTL
            || (s.runner.is_none() && self.created.elapsed() > PAIR_TTL)
    }
    fn close(&self) {
        let mut s = self.state.lock().unwrap();
        s.closed = true;
        s.active.take();
    }
    fn live(&self) -> bool {
        let s = self.state.lock().unwrap();
        !self.expired(&s) && s.seen.is_some_and(|t| t.elapsed() < ONLINE_TTL)
    }
    fn claim_runner(&self, runner: &str, model: Option<&str>) -> AppResult<()> {
        reject!(
            runner.len() != 36 || model.is_some_and(|m| m.is_empty() || m.len() > 200),
            "桥接身份或模型无效"
        );
        let mut s = self.state.lock().unwrap();
        if self.expired(&s) {
            return Err(offline());
        }
        reject!(
            s.runner.as_deref().is_some_and(|v| v != runner),
            Conflict,
            "此配对已被另一桥接进程使用，请重新配对"
        );
        s.runner = Some(runner.into());
        s.model = model.map(String::from);
        s.seen = Some(Instant::now());
        Ok(())
    }
    pub async fn poll(&self, runner: &str, model: &str) -> AppResult<Option<Job>> {
        self.claim_runner(runner, (!model.is_empty()).then_some(model))?;
        let mut rx = self
            .receiver
            .try_lock()
            .map_err(|_| AppError::Busy("已有桥接等待请求".into()))?;
        let fut = async {
            while let Some(job) = rx.recv().await {
                let s = self.state.lock().unwrap();
                if s.closed {
                    return None;
                }
                if s.active.as_ref().is_some_and(|a| a.id == job.id) {
                    return Some(job);
                }
            }
            None
        };
        Ok(tokio::time::timeout(Duration::from_secs(15), fut)
            .await
            .unwrap_or(None))
    }
    pub fn advertise_auth_required(&self, runner: &str) -> AppResult<()> {
        self.claim_runner(runner, None)?;
        let mut s = self.state.lock().unwrap();
        s.models.clear();
        s.mode = Some(BridgeMode::Chatgpt);
        s.account_label = None;
        s.auth_required = true;
        Ok(())
    }
    pub fn advertise(
        &self,
        runner: &str,
        model: &str,
        models: &[CodexModel],
        mode: Option<BridgeMode>,
        account_label: Option<&str>,
    ) -> AppResult<()> {
        reject!(
            models.is_empty()
                || models.len() > 100
                || models.iter().any(|e| e.model.is_empty()
                    || e.model.len() > 200
                    || e.display_name.len() > 800
                    || e.description.len() > 8000)
                || !models.iter().any(|e| e.model == model),
            "桥接模型列表无效"
        );
        let label = match account_label.map(str::trim).filter(|v| !v.is_empty()) {
            Some(v) if v.chars().count() <= 200 && !v.chars().any(char::is_control) => {
                Some(v.to_owned())
            }
            Some(_) => return Err(AppError::Validation("桥接账号展示标签无效".into())),
            None => None,
        };
        reject!(model.is_empty(), "桥接身份或模型无效");
        self.claim_runner(runner, Some(model))?;
        let mut s = self.state.lock().unwrap();
        (s.models, s.mode, s.account_label, s.auth_required) =
            (models.to_vec(), mode, label, false);
        Ok(())
    }
    pub fn event(&self, runner: &str, id: &str, event: Event) -> AppResult<bool> {
        let mut s = self.state.lock().unwrap();
        if self.expired(&s) || s.runner.as_deref() != Some(runner) {
            return Err(offline());
        }
        s.seen = Some(Instant::now());
        let Some(a) = s.active.as_ref().filter(|a| a.id == id) else {
            return Ok(false);
        };
        a.events
            .try_send(event)
            .map_err(|_| AppError::Busy("桥接输出过快或请求已停止".into()))?;
        Ok(true)
    }
    fn dispatch(
        self: &Arc<Self>,
        cap: usize,
        require_chatgpt: bool,
        job: Job,
    ) -> AppResult<(ActiveGuard, mpsc::Receiver<Event>)> {
        if !self.live() {
            return Err(offline());
        }
        let (tx, rx) = mpsc::channel(cap);
        {
            let mut s = self.state.lock().unwrap();
            reject!(require_chatgpt && s.mode != Some(BridgeMode::Chatgpt), "当前桥接不是 ChatGPT 官方授权模式。请在本机运行 Mario 设置页的桥接命令并配对，再点击跳转登录。");
            reject!(
                s.active.is_some(),
                Busy,
                "本机模型 正在处理另一请求，请稍后重试"
            );
            s.active = Some(Active {
                id: job.id.clone(),
                events: tx,
            });
        }
        let guard = ActiveGuard {
            connection: self.clone(),
            id: job.id.clone(),
        };
        self.jobs
            .try_send(job)
            .map_err(|_| AppError::Busy("本机桥接队列繁忙".into()))?;
        Ok((guard, rx))
    }
}
pub(crate) fn create() -> AppResult<(String, String)> {
    use rand::RngCore;
    let mut bytes = [0_u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);
    let token: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    let id = uuid::Uuid::new_v4().to_string();
    let (jobs, receiver) = mpsc::channel(4);
    let mut reg = registry().lock().unwrap();
    reg.retain(|_, c| {
        let exp = c.expired(&c.state.lock().unwrap());
        if exp {
            c.close();
        }
        !exp
    });
    reject!(reg.len() >= 1024, Busy, "桥接连接数已达上限");
    reg.insert(
        id.clone(),
        Arc::new(Connection {
            token_hash: hash(&token),
            created: Instant::now(),
            jobs,
            receiver: AsyncMutex::new(receiver),
            state: Mutex::new(State::default()),
        }),
    );
    Ok((id, token))
}
pub(crate) fn revoke(id: &str) {
    if let Some(c) = registry().lock().unwrap().remove(id) {
        c.close();
    }
}
pub(crate) fn authenticate(token: &str) -> AppResult<Arc<Connection>> {
    reject!(token.len() != 64, Auth, "桥接配对码无效");
    let th = hash(token);
    registry()
        .lock()
        .unwrap()
        .values()
        .find(|c| c.token_hash == th && !c.expired(&c.state.lock().unwrap()))
        .cloned()
        .ok_or_else(|| AppError::Auth("桥接配对已过期或被撤销，请重新配对".into()))
}
pub(crate) fn status(id: &str) -> CodexBridgeStatus {
    let reg = registry().lock().unwrap();
    let Some(c) = reg.get(id) else {
        return CodexBridgeStatus::default();
    };
    let s = c.state.lock().unwrap();
    let paired = !c.expired(&s);
    let online = paired && s.seen.is_some_and(|t| t.elapsed() < ONLINE_TTL);
    CodexBridgeStatus {
        paired,
        online,
        model: s.model.clone(),
        models: s.models.clone(),
        mode: paired.then_some(s.mode).flatten(),
        account_label: paired.then(|| s.account_label.clone()).flatten(),
        auth_required: paired && s.auth_required,
    }
}
pub(crate) fn validate_oauth_authorize_url(raw: &str) -> AppResult<String> {
    reject!(raw.len() > 8192, "ChatGPT OAuth 授权地址过长");
    let u = reqwest::Url::parse(raw)
        .map_err(|_| AppError::Validation("ChatGPT OAuth 授权地址无效".into()))?;
    reject!(
        u.scheme() != "https"
            || u.host_str() != Some("auth.openai.com")
            || u.port_or_known_default() != Some(443)
            || u.path() != "/api/accounts/authorize"
            || !u.username().is_empty()
            || u.password().is_some()
            || u.fragment().is_some(),
        "ChatGPT OAuth 授权地址不属于官方 auth.openai.com 端点"
    );
    let q: HashMap<String, String> = u.query_pairs().into_owned().collect();
    let redir_ok = q
        .get("redirect_uri")
        .and_then(|v| reqwest::Url::parse(v).ok())
        .is_some_and(|r| {
            r.scheme() == "http"
                && r.host_str() == Some("127.0.0.1")
                && r.port().is_some()
                && r.path() == "/auth/callback"
        });
    reject!(
        !redir_ok
            || q.get("response_type").map(String::as_str) != Some("code")
            || q.get("code_challenge_method").map(String::as_str) != Some("S256")
            || ["code_challenge", "state", "nonce"]
                .iter()
                .any(|k| q.get(*k).is_none_or(String::is_empty)),
        "ChatGPT OAuth 授权参数不完整或回环回调地址无效"
    );
    Ok(u.into())
}
pub(crate) async fn start_oauth(id: &str, new_account: bool) -> AppResult<String> {
    let conn = registry()
        .lock()
        .unwrap()
        .get(id)
        .cloned()
        .ok_or_else(offline)?;
    let job = Job {
        id: uuid::Uuid::new_v4().to_string(),
        model: String::new(),
        messages: Vec::new(),
        search: false,
        oauth_new_account: Some(new_account),
    };
    let (_guard, mut rx) = conn.dispatch(4, true, job)?;
    tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            let ev = rx.recv().await.ok_or_else(offline)?;
            if conn.expired(&conn.state.lock().unwrap()) {
                return Err(offline());
            }
            match ev {
                Event::OAuthReady { url } => return validate_oauth_authorize_url(&url),
                Event::Heartbeat => {}
                Event::Failure { reason } => return Err(reason.into()),
                _ => {
                    return Err(AppError::Model(
                        "本机桥接无法启动 ChatGPT OAuth 回环监听，请查看本机桥接终端".into(),
                    ))
                }
            }
        }
    })
    .await
    .map_err(|_| AppError::Model("等待本机桥接生成 ChatGPT OAuth 登录地址超时".into()))?
}
st! { pub(crate) struct BridgeProvider { id: String, model: String, events: Option<crate::ports::analysis::EventSender> } }
impl BridgeProvider {
    pub fn new(id: String, model: String) -> Self {
        Self {
            id,
            model,
            events: None,
        }
    }
    pub(crate) fn with_events(
        mut self,
        events: Option<crate::ports::analysis::EventSender>,
    ) -> Self {
        self.events = events;
        self
    }
    async fn generate(
        &self,
        messages: Vec<ChatMessage>,
        search: bool,
        delta: Option<super::streaming::DeltaCallback>,
    ) -> AppResult<SearchCompletion> {
        let conn = registry()
            .lock()
            .unwrap()
            .get(&self.id)
            .cloned()
            .ok_or_else(offline)?;
        let job = Job {
            id: uuid::Uuid::new_v4().to_string(),
            model: self.model.clone(),
            messages,
            search,
            oauth_new_account: None,
        };
        let (_guard, mut rx) = conn.dispatch(64, false, job)?;
        tokio::time::timeout(Duration::from_secs(240), async {
            loop {
                let ev = tokio::time::timeout(Duration::from_secs(35), rx.recv())
                    .await
                    .map_err(|_| offline())?;
                if conn.expired(&conn.state.lock().unwrap()) {
                    return Err(offline());
                }
                match ev {
                    Some(Event::Delta { text }) => {
                        if let Some(cb) = &delta {
                            cb(&text);
                        }
                    }
                    Some(Event::Complete { result }) if !result.content.trim().is_empty() => {
                        return Ok(result)
                    }
                    Some(Event::Heartbeat) => {}
                    Some(Event::Status { message }) => super::streaming::status(
                        &self.events,
                        message.chars().take(300).collect::<String>(),
                    ),
                    Some(Event::Failure { reason }) => return Err(reason.into()),
                    _ => {
                        return Err(AppError::Model(
                            "本机模型 调用失败或桥接已断开，请查看本机桥接窗口".into(),
                        ))
                    }
                }
            }
        })
        .await
        .map_err(|_| AppError::Model("本机模型 桥接请求超时".into()))?
    }
}
st! { struct ActiveGuard { connection: Arc<Connection>, id: String } }
impl Drop for ActiveGuard {
    fn drop(&mut self) {
        let mut s = self.connection.state.lock().unwrap();
        if s.active.as_ref().is_some_and(|a| a.id == self.id) {
            s.active.take();
        }
    }
}
impl BridgeProvider {
    async fn finish_completion(
        &self,
        messages: Vec<ChatMessage>,
        delta: Option<super::streaming::DeltaCallback>,
    ) -> AppResult<ModelCompletion> {
        let r = self.generate(messages, false, delta).await?;
        Ok(ModelCompletion {
            content: r.content,
            usage: r.usage,
            request_count: r.api_calls,
        })
    }
}
#[async_trait::async_trait]
impl ModelProvider for BridgeProvider {
    async fn complete(&self, messages: Vec<ChatMessage>) -> AppResult<ModelCompletion> {
        self.finish_completion(messages, None).await
    }
    async fn complete_stream(
        &self,
        messages: Vec<ChatMessage>,
        delta: super::streaming::DeltaCallback,
    ) -> AppResult<ModelCompletion> {
        self.finish_completion(messages, Some(delta)).await
    }
    async fn search(&self, messages: Vec<ChatMessage>) -> AppResult<SearchCompletion> {
        self.generate(messages, true, None).await
    }
    fn provider_name(&self) -> &str {
        "codex-bridge"
    }
    fn model_name(&self) -> &str {
        &self.model
    }
    fn accepts_concurrent_calls(&self) -> bool {
        false
    }
}
