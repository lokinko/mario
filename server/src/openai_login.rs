//! Website identity-only OIDC. No ChatGPT plan scopes or credential persistence.
use crate::{AppError, AppResult as R};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use jsonwebtoken::{decode, decode_header, jwk::JwkSet, Algorithm, DecodingKey, Validation};
use rand::RngCore;
use sha2::{Digest, Sha256};
use std::time::Duration;
pub(crate) const ISSUER: &str = "https://auth.openai.com";
const CALLBACK: &str = "api/auth/openai/callback";
st! {
    pub(crate) struct Config { pub client_id: String, pub redirect_uri: String, pub app_url: String, secret: Option<String> }
    pub(crate) struct OpenAiLogin { pub config: Config, client: reqwest::Client }
}
fn invalid(m: &str) -> AppError {
    AppError::Validation(m.into())
}
pub(crate) fn random() -> String {
    let mut b = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut b);
    URL_SAFE_NO_PAD.encode(b)
}
impl Config {
    fn parse(cid: String, uri: String, method: &str, secret: Option<String>) -> R<Self> {
        reject!(
            !cid.starts_with("oaiapp_") || cid.len() > 255 || cid.chars().any(char::is_whitespace),
            "MARIO_OPENAI_CLIENT_ID 必须为 OpenAI 签发的网站 OAuth client ID"
        );
        let u = reqwest::Url::parse(&uri).map_err(|_| invalid("MARIO_OPENAI_REDIRECT_URI 无效"))?;
        let local = matches!(u.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
        let pfx_ok = u
            .path()
            .strip_suffix(CALLBACK)
            .unwrap_or("")
            .split('/')
            .all(|s| {
                s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            });
        reject!(
            !(u.scheme() == "https" || (u.scheme() == "http" && local))
                || u.as_str() != uri || u.host_str().is_none() || !u.username().is_empty()
                || u.password().is_some() || u.query().is_some() || u.fragment().is_some()
                || !u.path().ends_with(&format!("/{CALLBACK}")) || !pfx_ok,
            "网站 OAuth 回调必须为 HTTPS（本机可用 HTTP），以 /api/auth/openai/callback 结尾且不含凭据、查询或片段"
        );
        let secret = secret.filter(|v| !v.is_empty());
        reject!(!matches!((method, secret.is_some()), ("none", false) | ("client_secret_basic", true)), "MARIO_OPENAI_TOKEN_AUTH_METHOD 只接受 none（无 secret）或 client_secret_basic（需 secret），须与 OpenAI 注册一致");
        Ok(Self {
            client_id: cid,
            app_url: uri.strip_suffix(CALLBACK).unwrap().to_owned(),
            redirect_uri: uri,
            secret,
        })
    }
    pub fn cookie_path(&self) -> &str {
        let s = self.app_url.find("://").unwrap() + 3;
        &self.app_url[self.app_url[s..].find('/').unwrap() + s..]
    }
    pub fn origin(&self) -> String {
        reqwest::Url::parse(&self.app_url)
            .unwrap()
            .origin()
            .ascii_serialization()
    }
    pub fn cookie(&self, name: &str, value: &str, max_age: u32) -> String {
        let sec = if self.redirect_uri.starts_with("https:") {
            "; Secure"
        } else {
            ""
        };
        format!(
            "{name}={value}; Path={}; HttpOnly; SameSite=Lax; Max-Age={max_age}{sec}",
            self.cookie_path()
        )
    }
}
impl OpenAiLogin {
    pub fn from_env() -> R<Option<Self>> {
        let env = |k| std::env::var(k).ok().filter(|v| !v.is_empty());
        let Some(cid) = env("MARIO_OPENAI_CLIENT_ID") else {
            reject!(
                ["MARIO_OPENAI_REDIRECT_URI", "MARIO_OPENAI_CLIENT_SECRET"]
                    .iter()
                    .any(|k| env(k).is_some()),
                "网站 OAuth 配置不完整：缺少 MARIO_OPENAI_CLIENT_ID",
            );
            return Ok(None);
        };
        let config = Config::parse(
            cid,
            env("MARIO_OPENAI_REDIRECT_URI")
                .ok_or_else(|| invalid("缺少 MARIO_OPENAI_REDIRECT_URI"))?,
            &env("MARIO_OPENAI_TOKEN_AUTH_METHOD").unwrap_or_else(|| "none".into()),
            env("MARIO_OPENAI_CLIENT_SECRET"),
        )?;
        let client = reqwest::Client::builder()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(20))
            .build()
            .map_err(|_| invalid("无法初始化 OpenAI 网站登录"))?;
        Ok(Some(Self { config, client }))
    }
    async fn discovery(&self) -> R<Discovery> {
        let resp = self
            .client
            .get(format!("{ISSUER}/.well-known/openid-configuration"))
            .send()
            .await
            .map_err(|_| invalid("OpenAI 登录服务暂不可用，请稍后重试"))?;
        let doc: Discovery = serde_json::from_value(bounded_json(resp).await?)
            .map_err(|_| invalid("OpenAI 身份配置无效"))?;
        let eps = [
            &doc.authorization_endpoint,
            &doc.token_endpoint,
            &doc.jwks_uri,
        ];
        reject!(
            doc.issuer != ISSUER || eps.iter().any(|v| !official_endpoint(v)),
            "OpenAI 身份配置端点校验失败"
        );
        Ok(doc)
    }
    pub async fn authorization_url(&self, state: &str, nonce: &str, verifier: &str) -> R<String> {
        let doc = self.discovery().await?;
        let mut url = reqwest::Url::parse(&doc.authorization_endpoint)
            .map_err(|_| invalid("OpenAI 授权地址无效"))?;
        let ch = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        url.query_pairs_mut().extend_pairs([
            ("client_id", self.config.client_id.as_str()),
            ("redirect_uri", &self.config.redirect_uri),
            ("response_type", "code"),
            ("scope", "openid profile email"),
            ("state", state),
            ("nonce", nonce),
            ("code_challenge_method", "S256"),
            ("code_challenge", &ch),
        ]);
        Ok(url.into())
    }
    pub async fn exchange(&self, code: &str, verifier: &str, nonce: &str) -> R<Identity> {
        let doc = self.discovery().await?;
        let jwks = self
            .client
            .get(doc.jwks_uri)
            .send()
            .await
            .map_err(|_| invalid("OpenAI 签名公钥暂不可用"))?;
        let keys: JwkSet = serde_json::from_value(bounded_json(jwks).await?)
            .map_err(|_| invalid("OpenAI 签名公钥无效"))?;
        let mut req = self.client.post(doc.token_endpoint).form(&[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("client_id", &self.config.client_id),
            ("redirect_uri", &self.config.redirect_uri),
            ("code_verifier", verifier),
        ]);
        if let Some(sec) = &self.config.secret {
            req = req.basic_auth(&self.config.client_id, Some(sec));
        }
        let resp = req
            .send()
            .await
            .map_err(|_| invalid("OpenAI 授权交换失败，请重新登录"))?;
        let val = bounded_json(resp).await?;
        let tok = val["id_token"]
            .as_str()
            .ok_or_else(|| invalid("OpenAI 未返回身份令牌"))?;
        verify_identity(tok, &self.config.client_id, nonce, &keys)
    }
}
ddto! {
    struct Discovery { issuer: String, authorization_endpoint: String, token_endpoint: String, jwks_uri: String }
    pub(crate) struct Identity { pub sub: String, #[serde(default)] pub email: String, #[serde(default)] pub email_verified: bool, nonce: String, aud: serde_json::Value, #[serde(default)] azp: Option<String>, iat: i64 }
}
fn official_endpoint(v: &str) -> bool {
    reqwest::Url::parse(v).is_ok_and(|u| {
        u.scheme() == "https"
            && u.host_str() == Some("auth.openai.com")
            && u.port_or_known_default() == Some(443)
            && u.username().is_empty()
            && u.password().is_none()
            && u.query().is_none()
            && u.fragment().is_none()
    })
}
async fn bounded_json(mut resp: reqwest::Response) -> R<serde_json::Value> {
    reject!(
        !resp.status().is_success(),
        "OpenAI 身份请求失败，请重新登录或稍后重试"
    );
    let mut bytes = Vec::new();
    while let Some(c) = resp
        .chunk()
        .await
        .map_err(|_| invalid("OpenAI 身份响应中断"))?
    {
        reject!(bytes.len() + c.len() > 256 * 1024, "OpenAI 身份响应过大");
        bytes.extend_from_slice(&c);
    }
    serde_json::from_slice(&bytes).map_err(|_| invalid("OpenAI 身份响应无效"))
}
fn verify_identity(token: &str, client: &str, nonce: &str, keys: &JwkSet) -> R<Identity> {
    let denied = || invalid("OpenAI 身份签名、受众或登录有效期校验失败");
    let hdr = decode_header(token).map_err(|_| denied())?;
    reject!(
        hdr.alg != Algorithm::RS256,
        "OpenAI 身份签名、受众或登录有效期校验失败"
    );
    let jwk = hdr
        .kid
        .as_ref()
        .and_then(|k| keys.find(k))
        .ok_or_else(denied)?;
    let key = DecodingKey::from_jwk(jwk).map_err(|_| denied())?;
    let mut v = Validation::new(Algorithm::RS256);
    v.set_audience(&[client]);
    v.set_issuer(&[ISSUER]);
    v.set_required_spec_claims(&["iss", "aud", "sub", "exp", "iat", "nonce"]);
    v.leeway = 5;
    v.validate_nbf = true;
    let id = decode::<Identity>(token, &key, &v)
        .map_err(|_| denied())?
        .claims;
    reject!(
        id.sub.is_empty()
            || id.sub.len() > 1024
            || id.nonce != nonce
            || id.iat > chrono::Utc::now().timestamp() + 5
            || id.azp.as_deref().is_some_and(|a| a != client)
            || (id.aud.as_array().is_some_and(|a| a.len() > 1)
                && id.azp.as_deref() != Some(client)),
        "OpenAI 身份签名、受众或登录有效期校验失败"
    );
    Ok(id)
}
