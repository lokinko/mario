//! Account-owned configuration and frozen connection checks through execution ports.
use crate::models::connection::{
    AccountModelCatalog, AccountModelCatalogInput, AntigravityStatus, ModelConfig,
    ModelConfigInput, ModelConfigSource, ModelConnectionTest, ServerModelCatalog,
};
use crate::models::provider::{
    model_key_binding, ModelProviderKind as PK, ModelTarget, ANTIGRAVITY_BASE_URL,
};
use crate::ports::account::AccountSession;
use crate::ports::ai_account::{ModelConfiguration, ModelSettingsStore};
use crate::ports::model::{
    AntigravityRuntime, BridgeRegistry, CatalogProtocol, ModelCatalog, ModelConnector,
};
use crate::{AppError, AppResult as R};
st! { pub(crate) struct ModelServices { pub connector: std::sync::Arc<dyn ModelConnector>, pub bridges: std::sync::Arc<dyn BridgeRegistry>, pub catalog: std::sync::Arc<dyn ModelCatalog>, pub antigravity: std::sync::Arc<dyn AntigravityRuntime>, pub server: Option<ServerOpenAi> } }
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
fn parse_antigravity_default_model(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|v| !v.is_empty() && !v.chars().any(|c| c.is_whitespace() || c.is_control()))
        .map(String::from)
}
pub(crate) fn configuration(
    db: &impl ModelConfiguration,
    srv: Option<&ServerOpenAi>,
) -> R<ModelConfig> {
    configuration_with_antigravity_default(
        db,
        srv,
        parse_antigravity_default_model(
            std::env::var("MARIO_ANTIGRAVITY_DEFAULT_MODEL")
                .ok()
                .as_deref(),
        ),
    )
}
fn configuration_with_antigravity_default(
    db: &impl ModelConfiguration,
    srv: Option<&ServerOpenAi>,
    antigravity_default: Option<String>,
) -> R<ModelConfig> {
    let mut cfg = db.model_config()?;
    let saved_source = db.model_source()?;
    if cfg.source == ModelConfigSource::Server || (srv.is_some() && saved_source.is_none()) {
        cfg.source = ModelConfigSource::Server;
        cfg.provider = PK::OpenaiResponses;
        cfg.base_url = OPENAI_URL.into();
        cfg.model = db
            .selected_server_model()?
            .or_else(|| srv.map(|s| s.model.clone()))
            .unwrap_or_default();
        cfg.has_api_key = srv.is_some();
    } else if srv.is_none() && saved_source.is_none() {
        if let Some(default_model) = antigravity_default {
            cfg.source = ModelConfigSource::Account;
            cfg.provider = PK::Antigravity;
            cfg.base_url = ANTIGRAVITY_BASE_URL.into();
            cfg.model = default_model;
            cfg.has_api_key = true;
        }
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
pub(crate) async fn antigravity_models(
    db: &impl AccountSession,
    sv: &ModelServices,
) -> R<AntigravityStatus> {
    db.without_account_lock(sv.antigravity.status()).await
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
        PK::CodexBridge | PK::Antigravity => unreachable!("non-native provider rejected above"),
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
    let credential = match cfg.provider {
        PK::CodexBridge => super::codex_bridge::id(db)?,
        PK::Antigravity => {
            reject!(
                cfg.base_url != ANTIGRAVITY_BASE_URL,
                "Antigravity 原生模型地址无效"
            );
            String::new()
        }
        _ => {
            crate::models::endpoint::validate_endpoint(&cfg.base_url)?;
            configured_model_key(db, cfg, srv)?
        }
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
/// Freeze credentials and their destination under the account lock; another device
/// may change its model settings while the model runs without the lock.
pub(super) fn frozen_credentials(
    db: &impl ModelConfiguration,
    server: Option<&ServerOpenAi>,
    config: &ModelConfig,
) -> R<Option<String>> {
    match config.provider {
        PK::CodexBridge => Ok(Some(super::codex_bridge::id(db)?)),
        PK::Antigravity => {
            reject!(
                config.base_url != ANTIGRAVITY_BASE_URL,
                "Antigravity 原生模型地址无效"
            );
            Ok(None)
        }
        _ => {
            crate::models::endpoint::validate_endpoint(&config.base_url)?;
            Ok(Some(configured_model_key(db, config, server)?))
        }
    }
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
    if i.provider == PK::Antigravity {
        reject!(
            i.base_url.trim().trim_end_matches('/') != ANTIGRAVITY_BASE_URL,
            "Antigravity 原生模型地址必须为 antigravity://local"
        );
        reject!(
            i.api_key.as_deref().is_some_and(|k| !k.trim().is_empty()),
            "Antigravity 原生模型无需且不能传入 API Key"
        );
        let model = i.model.trim();
        reject!(model.is_empty(), "请选择 Antigravity 模型");
        reject!(
            model.chars().any(|c| c.is_whitespace() || c.is_control()),
            "模型名称不能包含空格或控制字符"
        );
        let rev = db.revision()?;
        let status = antigravity_models(db, sv).await?;
        reject!(
            db.revision()? != rev,
            Conflict,
            "读取 Antigravity 模型目录期间账号资料已变化，请刷新后重试"
        );
        if !status.available {
            let reason = status
                .error
                .as_deref()
                .unwrap_or("未检测到可用的本机 Antigravity CLI");
            return Err(AppError::Validation(format!(
                "当前环境不可用 Antigravity 原生模型：{reason}"
            )));
        }
        reject!(
            !status.models.iter().any(|item| item.model == model),
            "此模型不在当前本机 Antigravity 可用模型目录中，请刷新模型列表后重新选择"
        );
        db.save_model_configuration(PK::Antigravity, ANTIGRAVITY_BASE_URL, model, None)?;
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
#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;
    use crate::models::connection::AntigravityModel;
    use std::sync::Arc;
    use tokio::sync::{oneshot, Mutex, Notify};
    struct StubCatalog;
    #[async_trait::async_trait]
    impl ModelCatalog for StubCatalog {
        async fn list(&self, _: &str) -> R<Vec<String>> {
            Ok(vec!["catalog-fixture".into()])
        }
        async fn list_provider(&self, _: CatalogProtocol, _: &str, _: &str) -> R<Vec<String>> {
            Ok(vec![])
        }
    }
    struct StubAntigravity(AntigravityStatus);
    #[async_trait::async_trait]
    impl AntigravityRuntime for StubAntigravity {
        async fn status(&self) -> AntigravityStatus {
            self.0.clone()
        }
    }
    struct AntigravityConnector;
    #[async_trait::async_trait]
    impl ModelConnector for AntigravityConnector {
        async fn test(&self, t: ModelTarget) -> R<ModelConnectionTest> {
            assert_eq!(t.config.provider, PK::Antigravity);
            assert_eq!(t.config.base_url, ANTIGRAVITY_BASE_URL);
            assert!(t.credential.is_empty());
            Ok(ModelConnectionTest {
                ok: true,
                model: t.config.model,
                latency_ms: 1,
            })
        }
    }
    fn antigravity_status() -> AntigravityStatus {
        AntigravityStatus {
            available: true,
            default_model: Some("gemini-4-neon-high".into()),
            models: vec![
                AntigravityModel {
                    model: "gemini-4-neon-high".into(),
                    display_name: "Gemini 4 Neon (High)".into(),
                    is_default: true,
                },
                AntigravityModel {
                    model: "claude-opus-5-5-high".into(),
                    display_name: "Claude Opus 5.5 (High)".into(),
                    is_default: false,
                },
            ],
            error: None,
        }
    }
    fn sv(antigravity: Arc<dyn AntigravityRuntime>, server: Option<ServerOpenAi>) -> ModelServices {
        ModelServices {
            connector: Arc::new(AntigravityConnector),
            bridges: Arc::new(crate::ai::management::BridgeRegistryAdapter),
            catalog: Arc::new(StubCatalog),
            antigravity,
            server,
        }
    }
    #[tokio::test]
    async fn antigravity_save_validates_catalog_and_tests_without_secret() {
        let db = Database::test();
        let services = sv(Arc::new(StubAntigravity(antigravity_status())), None);
        let _lock = db.lock_account().unwrap();
        let mk = || ModelConfigInput {
            source: ModelConfigSource::Account,
            provider: PK::Antigravity,
            base_url: ANTIGRAVITY_BASE_URL.into(),
            model: "claude-opus-5-5-high".into(),
            api_key: None,
        };
        let rev = db.revision().unwrap();
        for c in 0..3 {
            let mut bad = mk();
            match c {
                0 => bad.base_url = "https://example.test/v1".into(),
                1 => bad.api_key = Some("sk-not-allowed".into()),
                _ => bad.model = "unknown-antigravity-model".into(),
            }
            assert!(save(&db, bad, &services).await.is_err());
        }
        assert_eq!(db.revision().unwrap(), rev);
        let unavail = sv(
            Arc::new(StubAntigravity(AntigravityStatus {
                available: false,
                default_model: None,
                models: vec![],
                error: Some("未安装 agy".into()),
            })),
            None,
        );
        assert!(save(&db, mk(), &unavail)
            .await
            .unwrap_err()
            .to_string()
            .contains("未安装 agy"));
        let saved = save(&db, mk(), &services).await.unwrap();
        assert_eq!(
            (saved.provider, saved.model.as_str(), saved.has_api_key),
            (PK::Antigravity, "claude-opus-5-5-high", true)
        );
        assert!(db.model_credential().is_err());
        assert!(
            test_connection(&db, &AntigravityConnector, None)
                .await
                .unwrap()
                .ok
        );
        assert_eq!(frozen_credentials(&db, None, &saved).unwrap(), None);
        let mut tampered = saved.clone();
        tampered.base_url = "https://example.test/v1".into();
        assert!(frozen_credentials(&db, None, &tampered).is_err());
    }
    #[test]
    fn antigravity_default_model_applies_only_without_saved_source_or_site_openai() {
        let db = Database::test();
        let dm = parse_antigravity_default_model(Some("  gemini-4-neon-high  "));
        assert_eq!(dm.as_deref(), Some("gemini-4-neon-high"));
        assert!(parse_antigravity_default_model(Some("bad model")).is_none());
        let fb = configuration_with_antigravity_default(&db, None, dm.clone()).unwrap();
        assert_eq!(
            (fb.provider, fb.model.as_str(), fb.has_api_key),
            (PK::Antigravity, "gemini-4-neon-high", true)
        );
        let site = ServerOpenAi::new("site".into(), "key".into()).unwrap();
        assert_eq!(
            configuration_with_antigravity_default(&db, Some(&site), dm.clone())
                .unwrap()
                .source,
            ModelConfigSource::Server
        );
        db.save_model_configuration(PK::OpenaiChat, "https://example.test/v1", "p", None)
            .unwrap();
        assert_eq!(
            configuration_with_antigravity_default(&db, None, dm)
                .unwrap()
                .provider,
            PK::OpenaiChat
        );
    }
    struct WaitingAntigravity {
        entered: Notify,
        gate: Mutex<Option<oneshot::Receiver<()>>>,
    }
    #[async_trait::async_trait]
    impl AntigravityRuntime for WaitingAntigravity {
        async fn status(&self) -> AntigravityStatus {
            self.entered.notify_one();
            if let Some(g) = self.gate.lock().await.take() {
                let _ = g.await;
            }
            antigravity_status()
        }
    }
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn antigravity_selection_unlocks_and_rejects_stale_revision_after_probe() {
        for changed in [false, true] {
            let acc = crate::db::TestAccount::new();
            let (db, peer) = (acc.open(), acc.open());
            let (tx, rx) = oneshot::channel();
            let rt = Arc::new(WaitingAntigravity {
                entered: Notify::new(),
                gate: Mutex::new(Some(rx)),
            });
            let services = sv(rt.clone(), None);
            let outer = db.lock_account().unwrap();
            let mut pending = Box::pin(save(
                &db,
                ModelConfigInput {
                    source: ModelConfigSource::Account,
                    provider: PK::Antigravity,
                    base_url: ANTIGRAVITY_BASE_URL.into(),
                    model: "gemini-4-neon-high".into(),
                    api_key: None,
                },
                &services,
            ));
            tokio::time::timeout(std::time::Duration::from_secs(5), async {
                tokio::select! { _ = rt.entered.notified() => {}, r = pending.as_mut() => panic!("did not wait: {r:?}") }
            }).await.unwrap();
            if changed {
                let _l = peer.lock_account().unwrap();
                peer.set_setting("unrelated.antigravity", "changed")
                    .unwrap();
            }
            tx.send(()).unwrap();
            let res = pending.await;
            if changed {
                assert!(matches!(res, Err(AppError::Conflict(_))));
            } else {
                assert_eq!(res.unwrap().provider, PK::Antigravity);
            }
            drop(outer);
        }
    }
}
