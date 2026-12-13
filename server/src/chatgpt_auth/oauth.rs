use super::store::{Account, Tokens};
use super::SCOPES;
use super::{bounded_json, error, now, token_request, AppResult, AUTHORIZE, ISSUER, RESOURCE};
use axum::extract::{RawQuery, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::{response::IntoResponse, routing::get, Router};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use jsonwebtoken::{decode, decode_header, jwk::JwkSet, Algorithm, DecodingKey, Validation};
use rand::RngCore;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::oneshot;
ddto! {
    pub(super) struct Discovery { pub jwks_uri: String, pub revocation_endpoint: String, issuer: String }
    pub(super) struct Identity { pub sub: String, #[serde(default)] pub email: String, #[serde(default)] pub name: String, #[serde(default)] nonce: Option<String>, exp: u64 }
}
pub(super) async fn discovery(client: &reqwest::Client) -> AppResult<Discovery> {
    let resp = client
        .get(format!("{ISSUER}/.well-known/openid-configuration"))
        .send()
        .await
        .map_err(|_| error("读取 ChatGPT 身份配置失败"))?;
    reject!(!resp.status().is_success(), "ChatGPT 身份配置不可用");
    let doc: Discovery = serde_json::from_value(bounded_json(resp).await?)
        .map_err(|_| error("ChatGPT 身份配置无效"))?;
    reject!(doc.issuer != ISSUER, "ChatGPT 身份签发方不匹配");
    for ep in [&doc.jwks_uri, &doc.revocation_endpoint] {
        let u = reqwest::Url::parse(ep).map_err(|_| error("ChatGPT 身份端点无效"))?;
        reject!(
            u.scheme() != "https"
                || u.host_str() != Some("auth.openai.com")
                || u.port_or_known_default() != Some(443)
                || !u.username().is_empty()
                || u.password().is_some()
                || u.fragment().is_some(),
            "ChatGPT 身份端点不属于官方授权域名"
        );
    }
    Ok(doc)
}
pub(super) async fn verification_keys(client: &reqwest::Client) -> AppResult<JwkSet> {
    let disc = discovery(client).await?;
    let resp = client
        .get(disc.jwks_uri)
        .send()
        .await
        .map_err(|_| error("读取 ChatGPT 签名公钥失败"))?;
    reject!(!resp.status().is_success(), "ChatGPT 签名公钥不可用");
    serde_json::from_value(bounded_json(resp).await?).map_err(|_| error("ChatGPT 签名公钥格式无效"))
}
pub(super) fn verify_identity(
    token: &str,
    audience: &str,
    nonce: Option<&str>,
    keys: &JwkSet,
) -> AppResult<Identity> {
    let hdr = decode_header(token).map_err(|_| error("ChatGPT 身份令牌格式无效"))?;
    reject!(hdr.alg != Algorithm::RS256, "ChatGPT 身份签名算法不允许");
    let jwk = hdr
        .kid
        .as_ref()
        .and_then(|id| keys.find(id))
        .ok_or_else(|| error("ChatGPT 身份签名公钥未匹配"))?;
    let key = DecodingKey::from_jwk(jwk).map_err(|_| error("ChatGPT 身份签名公钥无效"))?;
    let mut v = Validation::new(Algorithm::RS256);
    v.set_audience(&[audience]);
    v.set_issuer(&[ISSUER]);
    v.set_required_spec_claims(&["exp", "iss", "aud", "sub"]);
    v.leeway = 0;
    let ident = decode::<Identity>(token, &key, &v)
        .map_err(|_| error("ChatGPT 身份签名、受众或有效期校验失败"))?
        .claims;
    reject!(
        ident.sub.is_empty()
            || ident.exp <= now()
            || nonce.is_some_and(|e| ident.nonce.as_deref() != Some(e)),
        "ChatGPT 身份或登录 nonce 校验失败"
    );
    Ok(ident)
}
fn random() -> String {
    let mut b = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut b);
    URL_SAFE_NO_PAD.encode(b)
}
st! { struct Attempt { state: String, nonce: String, verifier: String, redirect: String, existing: Option<Account> } }
impl Attempt {
    fn url(&self, host_id: &str) -> AppResult<reqwest::Url> {
        let mut url = reqwest::Url::parse(AUTHORIZE).map_err(|_| error("授权地址无效"))?;
        {
            let mut q = url.query_pairs_mut();
            let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(self.verifier.as_bytes()));
            q.extend_pairs([
                (
                    "client_id",
                    self.existing
                        .as_ref()
                        .map_or("dynamic_agent_client", |a| a.client_id.as_str()),
                ),
                ("ext_agent_host_id", host_id),
                ("response_type", "code"),
                ("redirect_uri", &self.redirect),
                ("scope", SCOPES),
                ("resource", RESOURCE),
                ("state", &self.state),
                ("nonce", &self.nonce),
                ("code_challenge_method", "S256"),
                ("code_challenge", &challenge),
            ]);
            if let Some(a) = &self.existing {
                if let Some(t) = &a.tokens {
                    q.append_pair("id_token_hint", &t.id_token);
                    if !super::plan_enabled(t) {
                        q.append_pair("prompt", "consent");
                    }
                }
                if !a.email.is_empty() {
                    q.append_pair("login_hint", &a.email);
                }
            } else {
                q.append_pair("agent_name_hint", "mario");
            }
        }
        Ok(url)
    }
    fn callback(&self, raw: &str) -> AppResult<Callback> {
        let mut fields = HashMap::new();
        for (k, v) in reqwest::Url::parse(&format!("http://127.0.0.1/?{raw}"))
            .map_err(|_| error("OAuth 回调无效"))?
            .query_pairs()
        {
            reject!(
                fields.insert(k.into_owned(), v.into_owned()).is_some(),
                "OAuth 回调包含重复字段"
            );
        }
        reject!(
            fields.get("state") != Some(&self.state),
            "OAuth state 不匹配"
        );
        if fields.contains_key("error") {
            return Ok(Callback::Denied);
        }
        let code = fields
            .remove("code")
            .filter(|v| !v.is_empty())
            .ok_or_else(|| error("OAuth 回调缺少授权码"))?;
        let client_id = match (&self.existing, fields.remove("client_id")) {
            (Some(a), Some(id)) if id == a.client_id => id,
            (Some(a), None) => a.client_id.clone(),
            (None, Some(id)) if !id.is_empty() && id != "dynamic_agent_client" => id,
            _ => return Err(error("OAuth 回调注册 ID 不匹配或缺失")),
        };
        Ok(Callback::Code { code, client_id })
    }
}
en! { enum Callback { Denied, Code { code: String, client_id: String }, } }
st! { struct Pending { attempt: Attempt, sender: Mutex<Option<oneshot::Sender<Callback>>> } }
async fn callback(
    State(p): State<Arc<Pending>>,
    headers: HeaderMap,
    RawQuery(raw): RawQuery,
) -> impl IntoResponse {
    let expected = reqwest::Url::parse(&p.attempt.redirect)
        .ok()
        .and_then(|u| u.port())
        .map(|port| format!("127.0.0.1:{port}"));
    let res = if headers.get(header::HOST).and_then(|v| v.to_str().ok()) != expected.as_deref()
        || raw.as_ref().is_none_or(|q| q.len() > 16 * 1024)
    {
        Err(error("OAuth 回调来源无效"))
    } else {
        p.attempt.callback(raw.as_deref().unwrap_or_default())
    };
    let (status, msg) = match res {
        Ok(cb) => match p.sender.lock().unwrap().take() {
            Some(tx) => {
                let denied = matches!(cb, Callback::Denied);
                let _ = tx.send(cb);
                (
                    StatusCode::OK,
                    if denied {
                        "已取消 ChatGPT 授权，可以关闭此页面。"
                    } else {
                        "ChatGPT 授权已返回，请回到 Mario 终端查看最终身份校验结果。可以关闭此页面。"
                    },
                )
            }
            None => (StatusCode::BAD_REQUEST, "此授权回调已处理。"),
        },
        Err(_) => (
            StatusCode::BAD_REQUEST,
            "授权回调校验失败，请回到原浏览器授权页面重试。",
        ),
    };
    (
        status,
        [
            ("Cache-Control", "no-store"),
            ("Referrer-Policy", "no-referrer"),
            (
                "Content-Security-Policy",
                "default-src 'none'; frame-ancestors 'none'",
            ),
        ],
        msg,
    )
}
struct Server(tokio::task::JoinHandle<()>);
impl Drop for Server {
    fn drop(&mut self) {
        self.0.abort();
    }
}
st! {
    pub(super) struct Authorized { pub tokens: Tokens, pub identity: Identity, pub client_id: String }
    pub(super) struct PendingAuthorization { pub url: String, pending: Arc<Pending>, receiver: oneshot::Receiver<Callback>, _server: Server }
}
pub(super) async fn start(
    host_id: &str,
    existing: Option<&Account>,
) -> AppResult<PendingAuthorization> {
    let l = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await?;
    let attempt = Attempt {
        state: random(),
        nonce: random(),
        verifier: random(),
        redirect: format!("http://127.0.0.1:{}/auth/callback", l.local_addr()?.port()),
        existing: existing.cloned(),
    };
    let url = attempt.url(host_id)?.into();
    let (tx, receiver) = oneshot::channel();
    let pending = Arc::new(Pending {
        attempt,
        sender: Mutex::new(Some(tx)),
    });
    let router = Router::new()
        .route("/auth/callback", get(callback))
        .with_state(pending.clone());
    let server = Server(tokio::spawn(async move {
        let _ = axum::serve(l, router).await;
    }));
    Ok(PendingAuthorization {
        url,
        pending,
        receiver,
        _server: server,
    })
}
pub(super) async fn complete(
    client: &reqwest::Client,
    auth: PendingAuthorization,
) -> AppResult<Authorized> {
    let PendingAuthorization {
        pending,
        receiver,
        _server,
        ..
    } = auth;
    let cb = tokio::time::timeout(Duration::from_secs(600), receiver)
        .await
        .map_err(|_| error("ChatGPT 登录等待超时，请重新登录"))?
        .map_err(|_| error("ChatGPT 登录回调已中止"))?;
    let Callback::Code { code, client_id } = cb else {
        return Err(error("用户取消了 ChatGPT 授权，本机账号未改动"));
    };
    let a = &pending.attempt;
    let resp = token_request(
        client,
        &[
            ("grant_type", "authorization_code"),
            ("client_id", &client_id),
            ("code", &code),
            ("code_verifier", &a.verifier),
            ("redirect_uri", &a.redirect),
            ("resource", RESOURCE),
        ],
    )
    .await?;
    let keys = verification_keys(client).await?;
    let idt = resp
        .id_token
        .as_deref()
        .ok_or_else(|| error("缺少 ChatGPT 身份令牌"))?;
    let ident = verify_identity(idt, &client_id, Some(&a.nonce), &keys)?;
    Ok(Authorized {
        tokens: resp.credentials(None, now())?,
        identity: ident,
        client_id,
    })
}
pub(super) async fn authorize(
    client: &reqwest::Client,
    host_id: &str,
    existing: Option<&Account>,
) -> AppResult<Authorized> {
    let auth = start(host_id, existing).await?;
    eprintln!("Continue with ChatGPT：正在打开系统浏览器，请登录并允许 Mario 使用订阅。10 分钟内有效；Ctrl+C 取消。");
    open_browser(auth.url.as_str())?;
    complete(client, auth).await
}
#[cfg(windows)]
fn open_browser(url: &str) -> AppResult<()> {
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    let (op, u): (Vec<u16>, Vec<u16>) = (
        "open".encode_utf16().chain(Some(0)).collect(),
        url.encode_utf16().chain(Some(0)).collect(),
    );
    if unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            op.as_ptr(),
            u.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    } as isize
        <= 32
    {
        return Err(error("无法打开系统浏览器，请检查默认浏览器设置后重试"));
    }
    Ok(())
}
#[cfg(not(windows))]
fn open_browser(url: &str) -> AppResult<()> {
    let mut child = std::process::Command::new(if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    })
    .arg(url)
    .stdin(std::process::Stdio::null())
    .stdout(std::process::Stdio::null())
    .stderr(std::process::Stdio::null())
    .spawn()
    .map_err(|_| error("无法打开系统浏览器，请检查默认浏览器设置后重试"))?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn registration_and_returning_flows_bind_client_state_and_host() {
        let mut p = Attempt {
            state: "expected".into(),
            nonce: "nonce".into(),
            verifier: "verifier".into(),
            redirect: "http://127.0.0.1:12345/auth/callback".into(),
            existing: None,
        };
        let f: HashMap<_, _> = p
            .url("urn:uuid:host")
            .unwrap()
            .query_pairs()
            .into_owned()
            .collect();
        assert_eq!(
            (
                f["client_id"].as_str(),
                f["agent_name_hint"].as_str(),
                f["code_challenge"].as_str()
            ),
            (
                "dynamic_agent_client",
                "mario",
                URL_SAFE_NO_PAD.encode(Sha256::digest(b"verifier")).as_str()
            )
        );
        for bad in [
            "code=s&client_id=i&state=wrong",
            "code=s&state=expected",
            "code=s&client_id=dynamic_agent_client&state=expected",
            "code=1&code=2&client_id=i&state=expected",
        ] {
            assert!(p.callback(bad).is_err());
        }
        assert!(matches!(
            p.callback("error=access_denied&state=expected").unwrap(),
            Callback::Denied
        ));
        p.existing = Some(Account {
            id: "local".into(),
            client_id: "issued".into(),
            subject: "sub".into(),
            email: "a@b".into(),
            name: String::new(),
            tokens: None,
        });
        assert!(matches!(
            p.callback("code=s&state=expected").unwrap(),
            Callback::Code { .. }
        ));
        assert!(p.callback("code=s&client_id=other&state=expected").is_err());
        assert_eq!(
            p.url("host")
                .unwrap()
                .query_pairs()
                .into_owned()
                .collect::<HashMap<_, _>>()["client_id"],
            "issued"
        );
    }
}
