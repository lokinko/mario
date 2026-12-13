//! Website OAuth HTTP adaptation. OpenAI tokens never leave this server.
use super::{bearer, HostedState};
use crate::accounts::{OpenAiAttempt, OpenAiIdentity};
use crate::openai_login::{self, OpenAiLogin, ISSUER};
use crate::{AppError, AppResult as R};
use axum::extract::{RawQuery, State};
use axum::http::{header, HeaderMap, HeaderValue};
use axum::response::{IntoResponse, Redirect, Response};
use axum::Json;
use serde::Deserialize;
use std::{collections::HashMap, sync::Arc};
fn login(h: &HostedState) -> R<&OpenAiLogin> {
    h.openai
        .as_ref()
        .ok_or_else(|| AppError::NotFound("管理员尚未配置 ChatGPT 网站登录".into()))
}
pub(super) async fn config(State(h): State<Arc<HostedState>>) -> Json<serde_json::Value> {
    Json(serde_json::json!({"enabled":h.openai.is_some()}))
}
st! { #[derive(Deserialize)] #[serde(deny_unknown_fields)] pub(super) struct Start { link: bool } }
pub(super) async fn start(
    State(host): State<Arc<HostedState>>,
    headers: HeaderMap,
    Json(input): Json<Start>,
) -> R<Response> {
    let login = login(&host)?;
    let _permit = host
        .auth_slots
        .try_acquire()
        .map_err(|_| AppError::RateLimit("登录请求过多，请稍后重试".into()))?;
    reject!(
        headers.get(header::ORIGIN).and_then(|v| v.to_str().ok())
            != Some(login.config.origin().as_str()),
        Auth,
        "请从 Mario 网站发起 ChatGPT 登录"
    );
    let link_token = input
        .link
        .then(|| bearer(&headers).map(str::to_owned))
        .transpose()?;
    if let Some(t) = &link_token {
        host.accounts.authenticate(t)?;
    }
    let (state, browser, verifier, nonce) = (
        openai_login::random(),
        openai_login::random(),
        openai_login::random(),
        openai_login::random(),
    );
    let url = login.authorization_url(&state, &nonce, &verifier).await?;
    let (accounts, client, redirect, saved) = (
        host.accounts.clone(),
        login.config.client_id.clone(),
        login.config.redirect_uri.clone(),
        browser.clone(),
    );
    tokio::task::spawn_blocking(move || {
        accounts.begin_openai(OpenAiAttempt {
            state: &state,
            browser: &saved,
            verifier: &verifier,
            nonce: &nonce,
            client: &client,
            redirect: &redirect,
            link_token: link_token.as_deref(),
        })
    })
    .await
    .map_err(|_| AppError::Auth("登录服务暂不可用".into()))??;
    let mut resp = Json(serde_json::json!({"url":url})).into_response();
    resp.headers_mut().insert(
        header::SET_COOKIE,
        cookie_header(login.config.cookie("mario_openai_login", &browser, 600))?,
    );
    Ok(resp)
}
fn cookie_header(v: String) -> R<HeaderValue> {
    v.parse()
        .map_err(|_| AppError::Validation("网站 OAuth Cookie 配置无效".into()))
}
fn read_cookie(headers: &HeaderMap, name: &str, len: usize) -> R<String> {
    let prefix = format!("{name}=");
    let mut vals = headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|p| p.trim().strip_prefix(prefix.as_str()));
    let v = vals
        .next()
        .ok_or_else(|| AppError::Auth("未找到登录浏览器，请从 Mario 重新发起".into()))?;
    reject!(
        vals.next().is_some()
            || v.len() != len
            || !v
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'),
        Auth,
        "登录浏览器校验失败"
    );
    Ok(v.into())
}
fn callback_fields(raw: &str) -> R<HashMap<String, String>> {
    reject!(raw.len() > 16 * 1024, Auth, "授权回调过大");
    let url = reqwest::Url::parse(&format!("http://callback.invalid/?{raw}"))
        .map_err(|_| AppError::Auth("授权回调无效".into()))?;
    let mut res = HashMap::new();
    for (k, v) in url.query_pairs() {
        reject!(
            res.insert(k.into_owned(), v.into_owned()).is_some(),
            Auth,
            "授权回调字段重复"
        );
    }
    Ok(res)
}
pub(super) async fn callback(
    State(host): State<Arc<HostedState>>,
    headers: HeaderMap,
    RawQuery(raw): RawQuery,
) -> R<Response> {
    let login = login(&host)?;
    let (status, token) = match complete(&host, &headers, raw.as_deref().unwrap_or_default()).await
    {
        Ok(session) => {
            let b = read_cookie(&headers, "mario_openai_login", 43)?;
            match host.accounts.stage_openai_result(&b, session) {
                Ok(t) => ("complete", Some(t)),
                Err(_) => ("failed", None),
            }
        }
        Err(AppError::Conflict(_)) => ("conflict", None),
        Err(_) => ("failed", None),
    };
    let mut resp =
        Redirect::to(&format!("{}#openai-login={status}", login.config.app_url)).into_response();
    let failed = token.is_none();
    let cookie = match token {
        Some(t) => login.config.cookie("mario_openai_result", &t, 120),
        None => login.config.cookie("mario_openai_login", "", 0),
    };
    resp.headers_mut()
        .insert(header::SET_COOKIE, cookie_header(cookie)?);
    if failed {
        resp.headers_mut().append(
            header::SET_COOKIE,
            cookie_header(login.config.cookie("mario_openai_result", "", 0))?,
        );
    }
    resp.headers_mut()
        .insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    Ok(resp)
}
pub(super) async fn finish(
    State(host): State<Arc<HostedState>>,
    headers: HeaderMap,
) -> R<Response> {
    let login = login(&host)?;
    reject!(
        headers.get(header::ORIGIN).and_then(|v| v.to_str().ok())
            != Some(login.config.origin().as_str()),
        Auth,
        "请从 Mario 网站完成登录"
    );
    let res = (|| {
        let b = read_cookie(&headers, "mario_openai_login", 43)?;
        let t = read_cookie(&headers, "mario_openai_result", 64)?;
        host.accounts.take_openai_result(&t, &b)
    })();
    let mut resp = match res {
        Ok(s) => Json(serde_json::json!({"linked":s.is_none(),"session":s})).into_response(),
        Err(e) => e.into_response(),
    };
    for name in ["mario_openai_login", "mario_openai_result"] {
        resp.headers_mut().append(
            header::SET_COOKIE,
            cookie_header(login.config.cookie(name, "", 0))?,
        );
    }
    Ok(resp)
}
async fn complete(
    host: &HostedState,
    headers: &HeaderMap,
    raw: &str,
) -> R<Option<crate::accounts::Session>> {
    let login = login(host)?;
    let _permit = host
        .auth_slots
        .try_acquire()
        .map_err(|_| AppError::RateLimit("登录服务繁忙".into()))?;
    let fields = callback_fields(raw)?;
    let browser = read_cookie(headers, "mario_openai_login", 43)?;
    let state = fields
        .get("state")
        .filter(|s| s.len() == 43)
        .ok_or_else(|| AppError::Auth("登录 state 无效".into()))?;
    let att = host.accounts.consume_openai(
        state,
        &browser,
        &login.config.client_id,
        &login.config.redirect_uri,
    )?;
    reject!(
        fields.contains_key("error") || fields.get("iss").is_some_and(|i| i != ISSUER),
        Auth,
        "ChatGPT 授权未完成"
    );
    let code = fields
        .get("code")
        .filter(|s| !s.is_empty() && s.len() <= 4096)
        .ok_or_else(|| AppError::Auth("缺少授权码".into()))?;
    let ident = login.exchange(code, &att.verifier, &att.nonce).await?;
    let (accounts, client) = (host.accounts.clone(), login.config.client_id.clone());
    tokio::task::spawn_blocking(move || {
        accounts.finish_openai(
            OpenAiIdentity {
                issuer: ISSUER,
                client: &client,
                subject: &ident.sub,
                email: &ident.email,
                email_verified: ident.email_verified,
            },
            att.link_session.as_deref(),
        )
    })
    .await
    .map_err(|_| AppError::Auth("登录服务暂不可用".into()))?
}
