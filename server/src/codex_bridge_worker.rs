//! Runs on the user's computer. Only listens on 127.0.0.1 briefly for official OAuth callbacks.
use crate::ai::bridge::{Event, Job};
use crate::models::connection::{BridgeMode, CodexModel};
use crate::{AppError, AppResult};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::{sync::mpsc, task::JoinHandle};
fn worker_url(address: &str, explicit_api: bool) -> AppResult<String> {
    let u =
        reqwest::Url::parse(address).map_err(|_| AppError::Validation("Mario 地址无效".into()))?;
    let local = matches!(u.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
    reject!(
        !(u.scheme() == "https" || (u.scheme() == "http" && local))
            || !u.username().is_empty()
            || u.password().is_some()
            || u.query().is_some()
            || u.fragment().is_some(),
        "桥接要求 HTTPS 地址（本机测试可用 HTTP），且不能含凭据、查询或片段"
    );
    Ok(format!(
        "{}{}/codex-bridge/worker",
        u.as_str().trim_end_matches('/'),
        if explicit_api { "" } else { "/api" }
    ))
}
fn poll_error(status: reqwest::StatusCode, auth_required: bool) -> AppError {
    use reqwest::StatusCode;
    let detail = match status {
        s if s.is_redirection() => "目标服务发生重定向。请使用生成配对码的 Mario 设置页所提供的启动命令。",
        StatusCode::UNAUTHORIZED => "配对码无效、已过期或被撤销。请在同一 Mario 站点重新生成配对码。",
        StatusCode::BAD_REQUEST if auth_required => "服务未接受待登录状态。请更新 Mario 站点，或先在本机执行 npm run chatgpt:auth -- login，再重新配对。",
        StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED => "目标服务没有提供桥接接口。请核对 Mario 服务地址及部署版本。",
        _ => "请核对 Mario 服务地址及部署版本，再重新配对。",
    };
    AppError::Model(format!(
        "桥接连接失败（HTTP {}）。{detail}",
        status.as_u16()
    ))
}
st! { #[derive(Clone)] struct ChatGptSession { account: String, session: String, account_label: Option<String>, model: String, models: Vec<CodexModel> } }
struct SessionState(Option<ChatGptSession>);
impl SessionState {
    fn auth_required(&self) -> bool {
        self.0.is_none()
    }
    fn model(&self) -> &str {
        self.0.as_ref().map_or("", |c| &c.model)
    }
    fn models(&self) -> &[CodexModel] {
        self.0.as_ref().map_or(&[], |c| &c.models)
    }
    fn account_label(&self) -> Option<&str> {
        self.0.as_ref().and_then(|c| c.account_label.as_deref())
    }
    fn check(&self) -> AppResult<()> {
        if let Some(c) = &self.0 {
            reject!(
                !matches!(
                    crate::chatgpt_auth::is_authorized(&c.account, &c.session),
                    Ok(true) | Err(AppError::Busy(_))
                ),
                "ChatGPT 授权已退出、失效或在终端被替换；请重新授权"
            );
        }
        Ok(())
    }
}
async fn load_session(account: String) -> AppResult<ChatGptSession> {
    let (account_label, session) = (
        crate::chatgpt_auth::account_label(&account)?,
        crate::chatgpt_auth::session(&account)?,
    );
    let models = crate::ai::chatgpt::ChatGptProvider::models(&account, &session).await?;
    let model = models
        .iter()
        .find(|e| e.is_default)
        .unwrap_or(&models[0])
        .model
        .clone();
    Ok(ChatGptSession {
        account,
        session,
        account_label,
        model,
        models,
    })
}
pub(crate) async fn run_chatgpt(address: &str, explicit_api: bool) -> AppResult<()> {
    let base = worker_url(address, explicit_api)?;
    let initial = if crate::chatgpt_auth::has_active_account()? {
        let acct = crate::chatgpt_auth::active_account()?;
        eprintln!("正在检查本机 ChatGPT 注册 {acct} 的模型列表…");
        match load_session(acct).await {
            Ok(s) => {
                eprintln!("本机 ChatGPT 模型已就绪：{}", s.model);
                Some(s)
            }
            Err(e) => {
                eprintln!("{e}；可在配对后于 Mario 网页设置点击“跳转 ChatGPT OAuth 登录”。");
                None
            }
        }
    } else {
        eprintln!("本机尚无已授权的 ChatGPT 账号；请先粘贴配对码连接 Mario，随后直接在网页设置点击“跳转 ChatGPT OAuth 登录”。");
        None
    };
    eprintln!("Mario 桥接接口：{base}\n请粘贴 Mario 设置页面生成的配对码，然后回车（不需要 ChatGPT 密码或 API Key）：");
    let mut token = String::new();
    std::io::stdin().read_line(&mut token)?;
    let token = token.trim().to_owned();
    reject!(
        token.len() != 64 || !token.bytes().all(|b| b.is_ascii_hexdigit()),
        "配对码格式无效"
    );
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(25))
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    let runner = uuid::Uuid::new_v4().to_string();
    eprintln!("正在连接；保持此进程运行，关闭窗口或按 Ctrl+C 即停止。配对最长有效 12 小时。");
    tokio::select! {
        r = work(&client, &base, &token, &runner, SessionState(initial)) => r,
        _ = tokio::signal::ctrl_c() => Ok(()),
    }
}
async fn work(
    client: &reqwest::Client,
    base: &str,
    token: &str,
    runner: &str,
    mut session: SessionState,
) -> AppResult<()> {
    let (mut connected, mut oauth_task): (bool, Option<JoinHandle<()>>) = (false, None);
    let (oauth_tx, mut oauth_rx) = mpsc::channel::<ChatGptSession>(2);
    loop {
        if !session.auth_required() && session.check().is_err() {
            eprintln!("本机 ChatGPT 授权已退出或失效，已切换为待登录状态；可在 Mario 网页设置点击“跳转 ChatGPT OAuth 登录”。");
            session = SessionState(None);
        }
        let poll = client.post(format!("{base}/poll")).bearer_auth(token).json(&json!({
            "runner": runner, "model": session.model(), "models": session.models(),
            "mode": BridgeMode::Chatgpt, "accountLabel": session.account_label(), "authRequired": session.auth_required(),
        })).send();
        let resp = tokio::select! {
            Some(next) = oauth_rx.recv() => { eprintln!("网页 ChatGPT OAuth 登录已完成，模型已就绪：{}", next.model); session = SessionState(Some(next)); continue; }
            r = poll => r,
        };
        let resp = match resp {
            Ok(r) => r,
            Err(_) => {
                eprintln!("连接中断，5 秒后重连；不会重放已开始的模型请求。");
                tokio::time::sleep(Duration::from_secs(5)).await;
                continue;
            }
        };
        if !resp.status().is_success() {
            if matches!(resp.status().as_u16(), 408 | 429 | 500 | 502 | 503 | 504) {
                eprintln!(
                    "桥接服务暂时不可用（HTTP {}），5 秒后自动重连。",
                    resp.status().as_u16()
                );
                tokio::time::sleep(Duration::from_secs(5)).await;
                continue;
            }
            return Err(poll_error(resp.status(), session.auth_required()));
        }
        let job: Option<Job> = resp.json().await.map_err(|_| {
            AppError::Model(
                "目标服务未返回有效的桥接响应。请核对 Mario 服务地址及部署版本。".into(),
            )
        })?;
        if !connected {
            eprintln!(
                "{}",
                if session.auth_required() {
                    "桥接已在线，请回到 Mario 设置点击“跳转 ChatGPT OAuth 登录”。"
                } else {
                    "桥接已在线，请回到 Mario 设置点击“启用本机模型”。"
                }
            );
            connected = true;
        }
        let Some(job) = job else { continue };
        if let Some(new_acct) = job.oauth_new_account {
            match crate::chatgpt_auth::begin_browser_login(new_acct).await {
                Ok(login) => {
                    send(
                        client,
                        base,
                        token,
                        runner,
                        &job.id,
                        Event::OAuthReady {
                            url: login.url.clone(),
                        },
                    )
                    .await?;
                    if let Some(prev) = oauth_task.take() {
                        prev.abort();
                    }
                    let tx = oauth_tx.clone();
                    oauth_task = Some(tokio::spawn(async move {
                        eprintln!("已在网页发起 ChatGPT OAuth 授权，等待本机 127.0.0.1 回调…");
                        match login.complete().await {
                            Ok(acct) => match load_session(acct).await {
                                Ok(s) => {
                                    let _ = tx.send(s).await;
                                }
                                Err(e) => eprintln!("读取 ChatGPT 模型目录失败：{e}"),
                            },
                            Err(e) => eprintln!("ChatGPT OAuth 登录未完成：{e}"),
                        }
                    }));
                }
                Err(e) => {
                    eprintln!("无法初始化本机 ChatGPT OAuth 回环监听：{e}");
                    let _ = send(client, base, token, runner, &job.id, Event::Error).await;
                }
            }
            continue;
        }
        if !session.models().iter().any(|e| e.model == job.model) {
            send(client, base, token, runner, &job.id, Event::Error).await?;
            eprintln!("请求的模型不在本机模型列表中，请刷新网页设置。");
            continue;
        }
        eprintln!("正在处理模型请求…");
        if execute(client, base, token, runner, job, &session)
            .await
            .is_err()
        {
            eprintln!("本次请求已中止或连接失败；不会自动重试推理。请在网页查看状态后重试。");
        } else {
            eprintln!("请求结束，等待下一次请求。");
        }
    }
}
async fn send(
    client: &reqwest::Client,
    base: &str,
    token: &str,
    runner: &str,
    id: &str,
    event: Event,
) -> AppResult<bool> {
    let r = client
        .post(format!("{base}/event"))
        .bearer_auth(token)
        .json(&json!({"runner": runner, "jobId": id, "event": event}))
        .send()
        .await?;
    reject!(!r.status().is_success(), Model, "桥接结果通道已断开");
    Ok(r.json::<Value>().await?["active"] == true)
}
async fn execute(
    client: &reqwest::Client,
    base: &str,
    token: &str,
    runner: &str,
    job: Job,
    session: &SessionState,
) -> AppResult<()> {
    let (buf, overflow) = (
        Arc::new(Mutex::new(String::new())),
        Arc::new(AtomicBool::new(false)),
    );
    let (cap, over) = (buf.clone(), overflow.clone());
    let cb = Box::new(move |d: &str| {
        let mut o = cap.lock().unwrap();
        if o.len() + d.len() <= 2 * 1024 * 1024 {
            o.push_str(d);
        } else {
            over.store(true, Ordering::Relaxed);
        }
    });
    let fut = async {
        match &session.0 {
            Some(c) => {
                crate::ai::chatgpt::ChatGptProvider::new(
                    job.model,
                    c.account.clone(),
                    c.session.clone(),
                )
                .generate(job.messages, job.search, Some(cb))
                .await
            }
            None => Err(AppError::Codex(
                crate::models::inference::CodexFailure::Unauthorized,
            )),
        }
    };
    tokio::pin!(fut);
    let mut tick = tokio::time::interval(Duration::from_millis(500));
    loop {
        tokio::select! {
            res = &mut fut => {
                let pend = std::mem::take(&mut *buf.lock().unwrap());
                if !pend.is_empty() && !send(client, base, token, runner, &job.id, Event::Delta { text: pend }).await? { return Ok(()); }
                let ev = match res.and_then(|r| { session.check()?; Ok(r) }) {
                    Ok(result) if !overflow.load(Ordering::Relaxed) => Event::Complete { result },
                    Ok(_) => Event::Error,
                    Err(AppError::Codex(reason)) => { eprintln!("{reason}"); Event::Failure { reason } }
                    Err(e) => { eprintln!("{e}"); Event::Error }
                };
                send(client, base, token, runner, &job.id, ev).await?;
                return Ok(());
            }
            _ = tick.tick() => {
                if let Err(e) = session.check() {
                    send(client, base, token, runner, &job.id, Event::Failure { reason: crate::models::inference::CodexFailure::Unauthorized }).await?;
                    return Err(e);
                }
                if overflow.load(Ordering::Relaxed) {
                    send(client, base, token, runner, &job.id, Event::Error).await?;
                    return Err(AppError::Model("ChatGPT 输出超出桥接缓冲区".into()));
                }
                let text = std::mem::take(&mut *buf.lock().unwrap());
                let ev = if text.is_empty() { Event::Heartbeat } else { Event::Delta { text } };
                if !send(client, base, token, runner, &job.id, ev).await? { return Ok(()); }
            }
        }
    }
}
