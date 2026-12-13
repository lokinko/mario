//! Model catalog fetching for the site OpenAI key and user-configured native endpoints.
use crate::ports::model::{CatalogProtocol, ModelCatalog};
use crate::{AppError, AppResult};
use reqwest::Client;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{future::Future, time::Duration};
use tokio::{sync::Mutex, time::Instant};
const MODELS_URL: &str = "https://api.openai.com/v1/models";
const MAX_BYTES: usize = 1024 * 1024;
const SUCCESS_TTL: Duration = Duration::from_secs(600);
const FAILURE_TTL: Duration = Duration::from_secs(30);
st! { #[derive(Default)] pub(crate) struct OpenAiModelCatalog { cache: CatalogCache } }
#[async_trait::async_trait]
impl ModelCatalog for OpenAiModelCatalog {
    async fn list(&self, api_key: &str) -> AppResult<Vec<String>> {
        self.cache.get(api_key, fetch_site_models(api_key)).await
    }
    async fn list_provider(
        &self,
        protocol: CatalogProtocol,
        base_url: &str,
        api_key: &str,
    ) -> AppResult<Vec<String>> {
        fetch_provider_models(protocol, base_url, api_key).await
    }
}
st! { struct CachedCatalog { credential_hash: [u8; 32], expires: Instant, result: Result<Vec<String>, String> } }
#[derive(Default)]
struct CatalogCache(Mutex<Option<CachedCatalog>>);
impl CatalogCache {
    async fn get(
        &self,
        api_key: &str,
        fetch: impl Future<Output = AppResult<Vec<String>>>,
    ) -> AppResult<Vec<String>> {
        let credential_hash: [u8; 32] = Sha256::digest(api_key.as_bytes()).into();
        let mut cached = self.0.lock().await;
        if let Some(e) = cached
            .as_ref()
            .filter(|e| e.credential_hash == credential_hash && e.expires > Instant::now())
        {
            return e.result.clone().map_err(AppError::Model);
        }
        let result = fetch.await.map_err(|e| e.to_string());
        let ttl = if result.is_ok() {
            SUCCESS_TTL
        } else {
            FAILURE_TTL
        };
        *cached = Some(CachedCatalog {
            credential_hash,
            expires: Instant::now() + ttl,
            result: result.clone(),
        });
        result.map_err(AppError::Model)
    }
}
fn unavailable(site: bool) -> AppError {
    AppError::Model(
        if site {
            "暂时无法读取站点模型目录，请稍后重试；当前选择仍然保留"
        } else {
            "暂时无法读取可用模型列表，请检查接口地址与网络，或直接添加自定义模型名"
        }
        .into(),
    )
}
fn shared_client() -> Option<Client> {
    static C: std::sync::LazyLock<Option<Client>> = std::sync::LazyLock::new(|| {
        Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(10))
            .build()
            .ok()
    });
    C.clone()
}
async fn read_body(mut resp: reqwest::Response, site: bool) -> AppResult<Vec<u8>> {
    let mut bytes = Vec::new();
    while let Some(c) = resp.chunk().await.map_err(|_| unavailable(site))? {
        if bytes.len() + c.len() > MAX_BYTES {
            return Err(unavailable(site));
        }
        bytes.extend_from_slice(&c);
    }
    Ok(bytes)
}
async fn fetch_site_models(api_key: &str) -> AppResult<Vec<String>> {
    let resp = shared_client()
        .ok_or_else(|| unavailable(true))?
        .get(MODELS_URL)
        .bearer_auth(api_key)
        .send()
        .await
        .map_err(|_| unavailable(true))?;
    if !resp.status().is_success() {
        return Err(AppError::Model(format!(
            "站点模型目录返回 HTTP {}，请稍后重试或联系管理员检查密钥权限",
            resp.status().as_u16()
        )));
    }
    let mut models = parse_models(&read_body(resp, true).await?)?;
    models.retain(|id| !id.contains(api_key));
    Ok(models)
}
async fn fetch_provider_models(
    protocol: CatalogProtocol,
    base_url: &str,
    api_key: &str,
) -> AppResult<Vec<String>> {
    let parsed = reqwest::Url::parse(&format!("{}/models", base_url.trim_end_matches('/')))
        .map_err(|_| unavailable(false))?;
    let official_openai = protocol == CatalogProtocol::Openai
        && parsed
            .host_str()
            .is_some_and(|h| h.eq_ignore_ascii_case("api.openai.com"));
    let req = shared_client()
        .ok_or_else(|| unavailable(false))?
        .get(parsed);
    let req = if protocol == CatalogProtocol::Anthropic {
        req.header("x-api-key", api_key)
            .header("anthropic-version", "2023-06-01")
    } else {
        req.bearer_auth(api_key)
    };
    let resp = req.send().await.map_err(|_| unavailable(false))?;
    if !resp.status().is_success() {
        let s = resp.status().as_u16();
        let msg = match s {
            401 | 403 => {
                format!("模型目录返回 HTTP {s}，请检查 API Key 权限或直接添加自定义模型名")
            }
            404 => {
                "模型目录返回 HTTP 404，该地址可能不支持模型列表接口，可直接添加自定义模型名".into()
            }
            _ => format!("模型目录返回 HTTP {s}，请检查接口地址或直接添加自定义模型名"),
        };
        return Err(AppError::Model(msg));
    }
    let bytes = read_body(resp, false).await?;
    let mut models = parse_list(&bytes, false, official_openai)?;
    models.retain(|id| !id.contains(api_key));
    Ok(models)
}
st! {
    #[derive(Deserialize)] struct ModelList { data: Vec<Model> }
    #[derive(Deserialize)] struct Model { id: String }
}
fn is_valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 200
        && id.is_ascii()
        && !id
            .bytes()
            .any(|c| c.is_ascii_whitespace() || c.is_ascii_control())
}
fn parse_models(bytes: &[u8]) -> AppResult<Vec<String>> {
    parse_list(bytes, true, true)
}
fn parse_list(bytes: &[u8], site: bool, official_openai: bool) -> AppResult<Vec<String>> {
    let val: ModelList = serde_json::from_slice(bytes).map_err(|_| unavailable(site))?;
    let (mut all, mut filtered) = (Vec::new(), Vec::new());
    for m in val.data {
        if !is_valid_id(&m.id) {
            return Err(unavailable(site));
        }
        let keep = if official_openai {
            text_candidate(&m.id)
        } else {
            compatible_text_candidate(&m.id)
        };
        if keep {
            filtered.push(m.id.clone());
        }
        all.push(m.id);
    }
    let mut out = if site || !filtered.is_empty() {
        filtered
    } else {
        all
    };
    out.sort();
    out.dedup();
    Ok(out)
}
fn compatible_text_candidate(id: &str) -> bool {
    let low = id.to_ascii_lowercase();
    !"embedding,rerank,moderation,whisper,dall-e,audio,realtime,transcribe,tts,image"
        .split(',')
        .any(|k| low.contains(k))
}
fn text_candidate(id: &str) -> bool {
    let fam = id
        .strip_prefix("ft:")
        .unwrap_or(id)
        .split(':')
        .next()
        .unwrap_or(id);
    let modern = fam
        .strip_prefix("gpt-")
        .and_then(|n| n.split(['-', '.']).next())
        .and_then(|g| g.parse::<u32>().ok())
        .is_some_and(|g| g >= 5);
    let reason = fam
        .strip_prefix('o')
        .and_then(|n| n.split('-').next())
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()));
    (modern || fam.starts_with("gpt-4o") || fam.starts_with("gpt-4.1") || reason)
        && !"audio,realtime,transcribe,tts,image,search,chat-latest"
            .split(',')
            .any(|k| fam.contains(k))
}
