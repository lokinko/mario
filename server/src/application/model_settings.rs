//! Account-owned configuration and frozen connection checks through execution ports.
use crate::models::connection::ServerModelCatalog;
use crate::models::connection::{AccountModelCatalog, AccountModelCatalogInput, ModelConfig};
use crate::models::connection::{ModelConfigInput, ModelConfigSource, ModelConnectionTest};
use crate::models::provider::{model_key_binding, ModelProviderKind as PK, ModelTarget};
use crate::ports::account::AccountSession;
use crate::ports::ai_account::{ModelConfiguration, ModelSettingsStore};
use crate::ports::model::{BridgeRegistry, CatalogProtocol, ModelCatalog, ModelConnector};
use crate::{AppError, AppResult as R};
st! { pub(crate) struct ModelServices { pub connector: std::sync::Arc<dyn ModelConnector>, pub bridges: std::sync::Arc<dyn BridgeRegistry>, pub catalog: std::sync::Arc<dyn ModelCatalog>, pub server: Option<ServerOpenAi> } }
st! { pub(crate) struct ServerOpenAi { model: String, credential: String } }
const OPENAI_URL: &str = "https://api.openai.com/v1";
impl ServerOpenAi {
    pub(crate) fn new(model: String, cred: String) -> R<Self> {
        let (m, c) = (model.trim(), cred.trim());
        reject!(
            m.is_empty() || c.is_empty() || c.contains(['\r', '\n']),
            "站点 OpenAI 的模型名称或密钥配置无效"
        );
        Ok(Self {
            model: m.into(),
            credential: c.into(),
        })
    }
}
pub(crate) fn configuration(
    db: &impl ModelConfiguration,
    srv: Option<&ServerOpenAi>,
) -> R<ModelConfig> {
    let mut cfg = db.model_config()?;
    if cfg.source == ModelConfigSource::Server || (srv.is_some() && db.model_source()?.is_none()) {
        cfg.source = ModelConfigSource::Server;
        cfg.provider = PK::OpenaiResponses;
        cfg.base_url = OPENAI_URL.into();
        cfg.model = db
            .selected_server_model()?
            .or_else(|| srv.map(|s| s.model.clone()))
            .unwrap_or_default();
        cfg.has_api_key = srv.is_some();
    }
    cfg.server_model = srv.map(|s| s.model.clone());
    Ok(cfg)
}
pub(crate) fn delete_key(
    db: &impl ModelSettingsStore,
    srv: Option<&ServerOpenAi>,
) -> R<ModelConfig> {
    reject!(
        configuration(db, srv)?.source == ModelConfigSource::Server,
        "站点密钥由管理员管理，无法从个人账号移除"
    );
    db.remove_model_credential()?;
    configuration(db, srv)
}
pub(crate) async fn server_models(
    db: &(impl ModelConfiguration + AccountSession),
    sv: &ModelServices,
) -> R<ServerModelCatalog> {
    let srv = sv
        .server
        .as_ref()
        .ok_or_else(|| AppError::Validation("站点尚未启用 OpenAI 服务".into()))?;
    let models = db
        .without_account_lock(sv.catalog.list(&srv.credential))
        .await??;
    Ok(ServerModelCatalog {
        models,
        default_model: srv.model.clone(),
    })
}
pub(crate) async fn account_models(
    db: &(impl ModelConfiguration + AccountSession),
    input: AccountModelCatalogInput,
    sv: &ModelServices,
) -> R<AccountModelCatalog> {
    reject!(
        !input.provider.is_native(),
        "请选择 OpenAI Chat Completions、OpenAI Responses 或 Anthropic Messages"
    );
    let base = input.base_url.trim().trim_end_matches('/').to_string();
    crate::models::endpoint::validate_endpoint(&base)?;
    let cred = match input.api_key.as_deref().map(str::trim) {
        Some(k) if !k.is_empty() => {
            reject!(k.contains(['\r', '\n']), "API Key 格式无效");
            k.to_string()
        }
        _ => {
            reject!(
                db.model_key_binding()?
                    .is_none_or(|b| b != model_key_binding(input.provider, &base)),
                "切换模型接口或地址时，请填写对应 API Key 后再获取可用模型"
            );
            db.model_credential()?
        }
    };
    let proto = match input.provider {
        PK::Anthropic => CatalogProtocol::Anthropic,
        PK::OpenaiResponses | PK::OpenaiChat => CatalogProtocol::Openai,
        PK::CodexBridge => unreachable!("non-native provider rejected above"),
    };
    let models = db
        .without_account_lock(sv.catalog.list_provider(proto, &base, &cred))
        .await??;
    Ok(AccountModelCatalog { models })
}
pub(crate) async fn test_connection(
    db: &(impl ModelConfiguration + AccountSession),
    conn: &dyn ModelConnector,
    srv: Option<&ServerOpenAi>,
) -> R<ModelConnectionTest> {
    let cfg = configuration(db, srv)?;
    let target = frozen_target(db, &cfg, srv)?;
    let started = std::time::Instant::now();
    let res = db.without_account_lock(conn.test(target.clone())).await?;
    tracing::debug!(target: "mario::timing", stage = "supplier", kind = "model_test", elapsed_us = started.elapsed().as_micros() as u64, success = res.is_ok());
    let res = res?;
    let cur = configuration(db, srv)?;
    reject!(
        serde_json::to_value(&cur)? != serde_json::to_value(&cfg)?
            || frozen_target(db, &cur, srv)
                .ok()
                .is_none_or(|c| c.credential != target.credential),
        Conflict,
        "测试期间模型配置已变化，请测试当前配置"
    );
    Ok(res)
}
fn frozen_target(
    db: &impl ModelConfiguration,
    cfg: &ModelConfig,
    srv: Option<&ServerOpenAi>,
) -> R<ModelTarget> {
    let credential = if cfg.provider == PK::CodexBridge {
        super::codex_bridge::id(db)?
    } else {
        crate::models::endpoint::validate_endpoint(&cfg.base_url)?;
        configured_model_key(db, cfg, srv)?
    };
    Ok(ModelTarget {
        config: cfg.clone(),
        credential,
    })
}
pub(crate) fn configured_model_key(
    db: &impl ModelConfiguration,
    cfg: &ModelConfig,
    srv: Option<&ServerOpenAi>,
) -> R<String> {
    if cfg.source == ModelConfigSource::Server {
        let srv = srv.ok_or_else(|| {
            AppError::Validation("站点尚未启用 OpenAI 服务，请联系管理员或配置个人模型".into())
        })?;
        reject!(
            cfg.provider != PK::OpenaiResponses
                || cfg.base_url != OPENAI_URL
                || cfg.model != configuration(db, Some(srv))?.model,
            "站点 OpenAI 配置已变化，请重新加载"
        );
        return Ok(srv.credential.clone());
    }
    reject!(
        db.model_key_binding()?
            .is_none_or(|b| b != model_key_binding(cfg.provider, &cfg.base_url)),
        "当前密钥不属于这个模型接口，请重新保存对应 API Key"
    );
    db.model_credential()
}
pub(crate) async fn save(
    db: &impl ModelSettingsStore,
    i: ModelConfigInput,
    sv: &ModelServices,
) -> R<ModelConfig> {
    let (srv, bridges) = (sv.server.as_ref(), sv.bridges.as_ref());
    if i.source == ModelConfigSource::Server {
        let srv = srv.ok_or_else(|| AppError::Validation("站点尚未启用 OpenAI 服务".into()))?;
        reject!(
            i.provider != PK::OpenaiResponses
                || i.base_url != OPENAI_URL
                || i.api_key.is_some()
                || i.model.trim().is_empty(),
            "请选择站点模型，地址和密钥由管理员配置"
        );
        let cur = configuration(db, Some(srv))?;
        if i.model != srv.model
            && !(cur.source == ModelConfigSource::Server && i.model == cur.model)
        {
            let rev = db.revision()?;
            let cat = server_models(db, sv).await?;
            reject!(
                db.revision()? != rev,
                Conflict,
                "读取模型目录期间账号资料已变化，请刷新后重试"
            );
            reject!(
                !cat.models.contains(&i.model),
                "此模型不在站点返回的文本模型目录中，请重新选择"
            );
        }
        db.save_server_model(&i.model)?;
        return configuration(db, Some(srv));
    }
    if i.provider == PK::CodexBridge {
        super::codex_bridge::save(db, &i.model, bridges)?;
        return configuration(db, srv);
    }
    let prev = db.model_config()?;
    reject!(
        prev.has_api_key
            && (i.provider != prev.provider
                || i.base_url.trim_end_matches('/') != prev.base_url.trim_end_matches('/'))
            && i.api_key.as_deref().is_none_or(|k| k.trim().is_empty()),
        "切换模型接口或地址时，请填写对应 API Key"
    );
    db.save_model_configuration(i.provider, &i.base_url, &i.model, i.api_key.as_deref())?;
    configuration(db, srv)
}
