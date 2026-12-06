//! Official OAuth for the LOCAL worker only. No API routes expose tokens or login.
mod crypto;
mod oauth;
mod store;
use crate::{AppError, AppResult};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use store::{Account, Store, Tokens};
const ISSUER: &str = "https://auth.openai.com";
const RESOURCE: &str = "https://api.openai.com/v1";
const AUTHORIZE: &str = "https://auth.openai.com/api/accounts/authorize";
const TOKEN: &str = "https://auth.openai.com/api/accounts/oauth/token";
const SCOPES: &str =
    "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";
fn error(msg: &str) -> AppError {
    AppError::Validation(msg.into())
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn client() -> AppResult<reqwest::Client> {
    static C: std::sync::LazyLock<Option<reqwest::Client>> = std::sync::LazyLock::new(|| {
        reqwest::Client::builder()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(25))
            .build()
            .ok()
    });
    C.clone()
        .ok_or_else(|| error("无法初始化 ChatGPT 授权连接"))
}
async fn bounded_json(mut resp: reqwest::Response) -> AppResult<serde_json::Value> {
    let mut bytes = Vec::new();
    while let Some(c) = resp
        .chunk()
        .await
        .map_err(|_| error("读取 ChatGPT 授权响应失败"))?
    {
        reject!(
            bytes.len() + c.len() > 256 * 1024,
            "ChatGPT 授权响应超出限制"
        );
        bytes.extend_from_slice(&c);
    }
    serde_json::from_slice(&bytes).map_err(|_| error("ChatGPT 授权响应格式无效"))
}
ddto! {
    struct TokenResponse { access_token: String, #[serde(default)] refresh_token: String, #[serde(default)] id_token: Option<String>, token_type: String, expires_in: u64, #[serde(default)] scope: Option<String>, #[serde(default)] earliest_refresh_at: Option<u64> }
}
impl TokenResponse {
    fn credentials(self, prev: Option<&Tokens>, received: u64) -> AppResult<Tokens> {
        let scopes: Vec<String> = match self.scope {
            Some(s) => s.split_whitespace().map(String::from).collect(),
            None => prev
                .ok_or_else(|| error("ChatGPT 没有返回授权范围"))?
                .scopes
                .clone(),
        };
        reject!(
            !scopes.iter().any(|s| s == "openid"),
            "ChatGPT 未授予身份权限"
        );
        reject!(
            !self.token_type.eq_ignore_ascii_case("bearer")
                || self.access_token.is_empty()
                || self.expires_in == 0
                || self.expires_in > 24 * 3600,
            "ChatGPT 返回了无效的令牌信息"
        );
        let id_token = self
            .id_token
            .or_else(|| prev.map(|v| v.id_token.clone()))
            .filter(|v| !v.is_empty())
            .ok_or_else(|| error("ChatGPT 没有返回身份令牌"))?;
        Ok(Tokens {
            session: prev.map_or_else(|| uuid::Uuid::new_v4().to_string(), |v| v.session.clone()),
            access_token: self.access_token,
            refresh_token: self.refresh_token,
            id_token,
            scopes,
            expires_at: received.saturating_add(self.expires_in),
            earliest_refresh_at: self.earliest_refresh_at.unwrap_or(0),
        })
    }
}
async fn token_request(
    client: &reqwest::Client,
    fields: &[(&str, &str)],
) -> AppResult<TokenResponse> {
    let resp = client
        .post(TOKEN)
        .form(fields)
        .send()
        .await
        .map_err(|_| error("ChatGPT 授权网络连接失败；请稍后重试"))?;
    let status = resp.status();
    let body = bounded_json(resp).await?;
    if !status.is_success() {
        return Err(token_error(&body, status.as_u16()));
    }
    serde_json::from_value(body)
        .map_err(|_| AppError::Auth("ChatGPT 令牌响应字段无效，请重新授权".into()))
}
fn token_error(body: &serde_json::Value, status: u16) -> AppError {
    const TERMINAL: &str = "invalid_grant,invalid_refresh_token,refresh_token_expired,refresh_token_invalidated,refresh_token_reused,token_expired";
    let code = body["error"]
        .as_str()
        .or_else(|| body["error"]["code"].as_str());
    if matches!(status, 400 | 401) && code.is_some_and(|c| TERMINAL.split(',').any(|t| t == c)) {
        AppError::Auth(
            "ChatGPT 可续期授权已失效，请运行 chatgpt:auth -- login --account <注册 ID> 重新授权"
                .into(),
        )
    } else {
        error("ChatGPT 拒绝了授权请求，请检查授权、工作区权限或稍后重试")
    }
}
fn plan_enabled(t: &Tokens) -> bool {
    !t.refresh_token.is_empty()
        && SCOPES
            .split_whitespace()
            .all(|s| t.scopes.iter().any(|v| v == s))
}
pub(crate) fn is_authorized(id: &str, session: &str) -> AppResult<bool> {
    Store::open()?.authorized(id, session)
}
pub(crate) fn session(id: &str) -> AppResult<String> {
    Store::open()?
        .account(id)?
        .tokens
        .as_ref()
        .filter(|t| plan_enabled(t))
        .map(|t| t.session.clone())
        .ok_or_else(|| {
            error("此 ChatGPT 注册未开启订阅使用或已退出，请 login --account <注册 ID> 重新授权")
        })
}
pub(crate) fn account_label(id: &str) -> AppResult<Option<String>> {
    Ok(Store::open()?.account(id)?.display_label())
}
pub(crate) fn has_active_account() -> AppResult<bool> {
    let s = Store::open()?;
    Ok(s.state
        .active
        .as_deref()
        .and_then(|id| s.state.accounts.iter().find(|a| a.id == id))
        .and_then(|a| a.tokens.as_ref())
        .is_some_and(plan_enabled))
}
pub(crate) fn active_account() -> AppResult<String> {
    let s = Store::open()?;
    let id = s
        .state
        .active
        .as_deref()
        .ok_or_else(|| error("请先运行 npm run chatgpt:auth -- login"))?;
    reject!(
        s.account(id)?.tokens.is_none(),
        "当前 ChatGPT 账号已退出，请重新登录"
    );
    Ok(id.into())
}
pub(crate) async fn access_token(id: &str, session: &str) -> AppResult<String> {
    let mut store = Store::open()?;
    let account = store.account(id)?.clone();
    let prev = account.tokens_for_session(session)?;
    let t = now();
    if prev.expires_at > t + 120 {
        return Ok(prev.access_token.clone());
    }
    if t < prev.earliest_refresh_at {
        return if prev.expires_at > t + 10 {
            Ok(prev.access_token.clone())
        } else {
            Err(error("ChatGPT 尚未允许刷新令牌，请稍后重试"))
        };
    }
    let c = client()?;
    let keys = oauth::verification_keys(&c).await?;
    let resp = match token_request(
        &c,
        &[
            ("grant_type", "refresh_token"),
            ("client_id", &account.client_id),
            ("refresh_token", &prev.refresh_token),
            ("resource", RESOURCE),
        ],
    )
    .await
    {
        Ok(r) => r,
        Err(f) => {
            if matches!(f, AppError::Auth(_)) {
                clear_tokens(&mut store, id)?;
            }
            return Err(f);
        }
    };
    let validated = (|| {
        if let Some(idt) = resp.id_token.as_deref() {
            let ident = oauth::verify_identity(idt, &account.client_id, None, &keys)?;
            reject!(
                ident.sub != account.subject,
                "刷新后的 ChatGPT 身份不匹配，请重新授权"
            );
        }
        resp.credentials(Some(prev), now())
    })();
    let tokens = match validated {
        Ok(t) if !t.refresh_token.is_empty() => t,
        _ => {
            clear_tokens(&mut store, id)?;
            return Err(error(
                "刷新后的 ChatGPT 凭据校验失败，旧令牌已停用，请重新授权",
            ));
        }
    };
    let (enabled, token) = (plan_enabled(&tokens), tokens.access_token.clone());
    store
        .state
        .accounts
        .iter_mut()
        .find(|a| a.id == id)
        .unwrap()
        .tokens = Some(tokens);
    store.save().map_err(|_| {
        error("ChatGPT 已刷新但无法原子保存本机凭据，请检查磁盘权限并重新授权；不会重放推理")
    })?;
    reject!(!enabled, "ChatGPT 订阅使用权限已关闭，请重新授权");
    Ok(token)
}
fn clear_tokens(store: &mut Store<'_>, id: &str) -> AppResult<()> {
    store
        .state
        .accounts
        .iter_mut()
        .find(|a| a.id == id)
        .ok_or_else(|| error("本机注册不存在"))?
        .tokens = None;
    store.save()
}
pub(crate) async fn command(args: &[String]) -> AppResult<()> {
    let usage = || {
        error("用法：chatgpt:auth -- login [--new | --account <注册 ID>] | status | select <注册 ID> | logout [注册 ID]")
    };
    match args.first().map(String::as_str) {
        Some("login") => match &args[1..] {
            [] => login(None).await,
            [f] if f == "--new" => login(Some(None)).await,
            [f, id] if f == "--account" => login(Some(Some(id.as_str()))).await,
            _ => Err(usage()),
        },
        Some("status") if args.len() == 1 => {
            let s = Store::open()?;
            eprintln!("本机凭据加密后端：{}", s.cipher_provider());
            if s.state.accounts.is_empty() {
                eprintln!("尚无 ChatGPT 授权账号。运行 npm run chatgpt:auth -- login");
            }
            for a in &s.state.accounts {
                let mark = if s.state.active.as_deref() == Some(&a.id) {
                    "*"
                } else {
                    " "
                };
                let lbl = a.display_label().unwrap_or_else(|| "未提供展示信息".into());
                let st = match a.tokens.as_ref() {
                    Some(t) if plan_enabled(t) => "已保存订阅授权（实际可用性需连接测试；用量：https://chatgpt.com/settings/usage）",
                    Some(_) => "已登录，订阅使用未开启；login --account <注册 ID> 重新授权",
                    None => "已退出",
                };
                eprintln!("{mark} {} · {lbl} · {st}", a.id);
            }
            Ok(())
        }
        Some("select") if args.len() == 2 => {
            let mut s = Store::open()?;
            reject!(
                s.account(&args[1])?.tokens.is_none(),
                "此账号已退出，请先 login --account <注册 ID>"
            );
            s.state.active = Some(args[1].clone());
            s.save()?;
            eprintln!(
                "已切换本机默认账号；已运行的桥接仍绑定原账号，切换桥接账号请重新配对并重启。"
            );
            Ok(())
        }
        Some("logout") if args.len() <= 2 => logout(args.get(1).map(String::as_str)).await,
        _ => Err(usage()),
    }
}
st! { pub(crate) struct BrowserLogin { pub url: String, existing: Option<Account>, auth: oauth::PendingAuthorization } }
pub(crate) async fn begin_browser_login(new_account: bool) -> AppResult<BrowserLogin> {
    let (host_id, existing) = {
        let s = Store::open()?;
        let ex = (!new_account)
            .then(|| {
                s.state
                    .active
                    .as_deref()
                    .and_then(|id| s.account(id).ok().cloned())
            })
            .flatten();
        (s.state.host_id.clone(), ex)
    };
    let auth = oauth::start(&host_id, existing.as_ref()).await?;
    Ok(BrowserLogin {
        url: auth.url.clone(),
        existing,
        auth,
    })
}
impl BrowserLogin {
    pub(crate) async fn complete(self) -> AppResult<String> {
        let res = oauth::complete(&client()?, self.auth).await?;
        let mut s = Store::open()?;
        save_authorized_account(&mut s, self.existing.as_ref(), res)
    }
}
fn save_authorized_account(
    store: &mut Store<'_>,
    existing: Option<&Account>,
    res: oauth::Authorized,
) -> AppResult<String> {
    let (tokens, ident) = (res.tokens, res.identity);
    let enabled = plan_enabled(&tokens);
    reject!(
        existing.is_some_and(|a| a.subject != ident.sub || a.client_id != res.client_id),
        "ChatGPT 返回了不同的账号身份，原凭据未改动；新增账号请用切换新账号或 login --new",
    );
    let id = if let Some(a) = store
        .state
        .accounts
        .iter_mut()
        .find(|a| a.client_id == res.client_id && a.subject == ident.sub)
    {
        a.email = ident.email;
        a.name = ident.name;
        a.tokens = Some(tokens);
        a.id.clone()
    } else {
        let id = uuid::Uuid::new_v4().to_string();
        store.state.accounts.push(Account {
            id: id.clone(),
            client_id: res.client_id,
            subject: ident.sub,
            email: ident.email,
            name: ident.name,
            tokens: Some(tokens),
        });
        id
    };
    store.state.active = Some(id.clone());
    store.save()?;
    if enabled {
        eprintln!("ChatGPT 官方授权已保存至本机，注册 ID：{id}。连接 Mario 时请复制其设置页的桥接启动命令。用量：https://chatgpt.com/settings/usage");
    } else {
        eprintln!("已保存 ChatGPT 身份注册：{id}，但尚未开启订阅使用；不会调用模型。请运行 npm run chatgpt:auth -- login --account {id} 重新同意完整授权。");
    }
    Ok(id)
}
async fn login(selection: Option<Option<&str>>) -> AppResult<()> {
    let mut store = Store::open()?;
    let existing = match selection {
        Some(None) => None,
        Some(Some(id)) => Some(store.account(id)?.clone()),
        None => store
            .state
            .active
            .as_deref()
            .map(|id| store.account(id).cloned())
            .transpose()?,
    };
    let res = oauth::authorize(&client()?, &store.state.host_id, existing.as_ref()).await?;
    save_authorized_account(&mut store, existing.as_ref(), res).map(|_| ())
}
async fn logout(id: Option<&str>) -> AppResult<()> {
    let mut store = Store::open()?;
    let id = id
        .or(store.state.active.as_deref())
        .ok_or_else(|| error("没有可退出的 ChatGPT 账号"))?
        .to_owned();
    let account = store.account(&id)?.clone();
    clear_tokens(&mut store, &id)?;
    drop(store);
    let mut confirmed = account
        .tokens
        .as_ref()
        .is_none_or(|t| t.refresh_token.is_empty());
    eprintln!(
        "本机令牌已清除，正在尝试撤销远端可续期会话；中断此步骤时请到 ChatGPT 设置确认断开。"
    );
    if let Some(tokens) = account.tokens.filter(|t| !t.refresh_token.is_empty()) {
        let rev = async {
            let c = client()?;
            let disc = oauth::discovery(&c).await?;
            for attempt in 0..3 {
                match c
                    .post(&disc.revocation_endpoint)
                    .form(&[
                        ("token", tokens.refresh_token.as_str()),
                        ("token_type_hint", "refresh_token"),
                        ("client_id", &account.client_id),
                    ])
                    .send()
                    .await
                {
                    Ok(r) if r.status() == reqwest::StatusCode::OK => {
                        return Ok::<_, AppError>(true)
                    }
                    Ok(r) if !r.status().is_server_error() => return Ok(false),
                    _ => {}
                }
                if attempt < 2 {
                    tokio::time::sleep(Duration::from_secs(1 << attempt)).await;
                }
            }
            Ok(false)
        };
        confirmed = rev.await.unwrap_or(false);
    }
    if confirmed {
        eprintln!("已退出并撤销此 ChatGPT 可续期会话；注册信息与本机 host ID 保留。");
    } else {
        eprintln!("已清除本机令牌，但未确认远端撤销。请到 ChatGPT 设置断开 Mario：https://chatgpt.com/settings/usage");
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn terminal_refresh_codes_are_distinct_from_temporary_or_client_failures() {
        for code in [
            "invalid_grant",
            "invalid_refresh_token",
            "token_expired",
            "refresh_token_expired",
            "refresh_token_invalidated",
            "refresh_token_reused",
        ] {
            let body =
                serde_json::json!({"error": code, "error_description": "never-echo-this-secret"});
            let f = token_error(&body, 400);
            assert!(
                matches!(f, AppError::Auth(_)) && !f.to_string().contains("never-echo-this-secret")
            );
            assert!(!matches!(token_error(&body, 503), AppError::Auth(_)));
        }
        assert!(!matches!(
            token_error(&serde_json::json!({"error": "invalid_client"}), 401),
            AppError::Auth(_)
        ));
    }
}
