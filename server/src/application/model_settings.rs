//! Account-owned configuration and frozen connection checks through execution ports.
#[cfg(test)]
use crate::db::Database;
use crate::{
    models::{
        connection::{
            AccountModelCatalog, AccountModelCatalogInput, AntigravityStatus, ModelConfig,
            ModelConfigInput, ModelConfigSource, ModelConnectionTest, ServerModelCatalog,
        },
        provider::{model_key_binding, ModelProviderKind, ModelTarget, ANTIGRAVITY_BASE_URL},
    },
    ports::{
        account::AccountSession,
        ai_account::{ModelConfiguration, ModelSettingsStore},
        model::{
            AntigravityRuntime, BridgeRegistry, CatalogProtocol, ModelCatalog, ModelConnector,
        },
    },
    AppError, AppResult,
};
pub(crate) struct ModelServices {
    pub connector: std::sync::Arc<dyn ModelConnector>,
    pub bridges: std::sync::Arc<dyn BridgeRegistry>,
    pub catalog: std::sync::Arc<dyn ModelCatalog>,
    pub antigravity: std::sync::Arc<dyn AntigravityRuntime>,
    pub server: Option<ServerOpenAi>,
}

/// Process-owned credential. Never serialized, logged, or stored in tenant settings.
pub(crate) struct ServerOpenAi {
    model: String,
    credential: String,
}
const OPENAI_URL: &str = "https://api.openai.com/v1";
impl ServerOpenAi {
    pub(crate) fn new(model: String, credential: String) -> AppResult<Self> {
        if model.trim().is_empty()
            || credential.trim().is_empty()
            || credential.contains(['\r', '\n'])
        {
            return Err(AppError::Validation(
                "站点 OpenAI 的模型名称或密钥配置无效".into(),
            ));
        }
        Ok(Self {
            model: model.trim().into(),
            credential: credential.trim().into(),
        })
    }
}

fn parse_antigravity_default_model(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|value| {
            !value.is_empty() && !value.chars().any(|c| c.is_whitespace() || c.is_control())
        })
        .map(String::from)
}

fn antigravity_default_model_from_env() -> Option<String> {
    parse_antigravity_default_model(
        std::env::var("MARIO_ANTIGRAVITY_DEFAULT_MODEL")
            .ok()
            .as_deref(),
    )
}

pub(crate) fn configuration(
    db: &impl ModelConfiguration,
    server: Option<&ServerOpenAi>,
) -> AppResult<ModelConfig> {
    configuration_with_antigravity_default(db, server, antigravity_default_model_from_env())
}

fn configuration_with_antigravity_default(
    db: &impl ModelConfiguration,
    server: Option<&ServerOpenAi>,
    antigravity_default: Option<String>,
) -> AppResult<ModelConfig> {
    let mut config = db.model_config()?;
    let saved_source = db.model_source()?;
    if config.source == ModelConfigSource::Server || (server.is_some() && saved_source.is_none()) {
        config.source = ModelConfigSource::Server;
        config.provider = ModelProviderKind::OpenaiResponses;
        config.base_url = OPENAI_URL.into();
        config.model = db
            .selected_server_model()?
            .or_else(|| server.map(|s| s.model.clone()))
            .unwrap_or_default();
        config.has_api_key = server.is_some();
    } else if server.is_none() && saved_source.is_none() {
        if let Some(default_model) = antigravity_default {
            config.source = ModelConfigSource::Account;
            config.provider = ModelProviderKind::Antigravity;
            config.base_url = ANTIGRAVITY_BASE_URL.into();
            config.model = default_model;
            config.has_api_key = true;
        }
    }
    config.server_model = server.map(|s| s.model.clone());
    Ok(config)
}

pub(crate) fn delete_key(
    db: &impl ModelSettingsStore,
    server: Option<&ServerOpenAi>,
) -> AppResult<ModelConfig> {
    if configuration(db, server)?.source == ModelConfigSource::Server {
        return Err(AppError::Validation(
            "站点密钥由管理员管理，无法从个人账号移除".into(),
        ));
    }
    db.remove_model_credential()?;
    configuration(db, server)
}

pub(crate) async fn server_models(
    db: &(impl ModelConfiguration + AccountSession),
    services: &ModelServices,
) -> AppResult<ServerModelCatalog> {
    let server = services
        .server
        .as_ref()
        .ok_or_else(|| AppError::Validation("站点尚未启用 OpenAI 服务".into()))?;
    let models = db
        .without_account_lock(services.catalog.list(&server.credential))
        .await??;
    Ok(ServerModelCatalog {
        models,
        default_model: server.model.clone(),
    })
}

pub(crate) async fn antigravity_models(
    db: &impl AccountSession,
    services: &ModelServices,
) -> AppResult<AntigravityStatus> {
    db.without_account_lock(services.antigravity.status()).await
}

pub(crate) async fn account_models(
    db: &(impl ModelConfiguration + AccountSession),
    input: AccountModelCatalogInput,
    services: &ModelServices,
) -> AppResult<AccountModelCatalog> {
    if !input.provider.is_native() {
        return Err(AppError::Validation(
            "请选择 OpenAI Chat Completions、OpenAI Responses 或 Anthropic Messages".into(),
        ));
    }
    let base_url = input.base_url.trim().trim_end_matches('/').to_string();
    crate::models::endpoint::validate_endpoint(&base_url)?;
    let credential = match input.api_key.as_deref().map(str::trim) {
        Some(key) if !key.is_empty() => {
            if key.contains(['\r', '\n']) {
                return Err(AppError::Validation("API Key 格式无效".into()));
            }
            key.to_string()
        }
        _ => {
            if db
                .model_key_binding()?
                .is_none_or(|binding| binding != model_key_binding(input.provider, &base_url))
            {
                return Err(AppError::Validation(
                    "切换模型接口或地址时，请填写对应 API Key 后再获取可用模型".into(),
                ));
            }
            db.model_credential()?
        }
    };
    let protocol = match input.provider {
        ModelProviderKind::Anthropic => CatalogProtocol::Anthropic,
        ModelProviderKind::OpenaiResponses | ModelProviderKind::OpenaiChat => {
            CatalogProtocol::Openai
        }
        ModelProviderKind::CodexBridge | ModelProviderKind::Antigravity => {
            unreachable!("non-native provider rejected above")
        }
    };
    let models = db
        .without_account_lock(
            services
                .catalog
                .list_provider(protocol, &base_url, &credential),
        )
        .await??;
    Ok(AccountModelCatalog { models })
}
pub(crate) async fn test_connection(
    db: &(impl ModelConfiguration + AccountSession),
    connector: &dyn ModelConnector,
    server: Option<&ServerOpenAi>,
) -> AppResult<ModelConnectionTest> {
    let config = configuration(db, server)?;
    let target = frozen_target(db, &config, server)?;
    let started = std::time::Instant::now();
    let result = db
        .without_account_lock(connector.test(target.clone()))
        .await?;
    tracing::debug!(target: "mario::timing", stage = "supplier", kind = "model_test", elapsed_us = started.elapsed().as_micros() as u64, success = result.is_ok());
    let result = result?;
    let current = configuration(db, server)?;
    if serde_json::to_value(&current)? != serde_json::to_value(&config)?
        || frozen_target(db, &current, server)
            .ok()
            .is_none_or(|current| current.credential != target.credential)
    {
        return Err(AppError::Conflict(
            "测试期间模型配置已变化，请测试当前配置".into(),
        ));
    }
    Ok(result)
}
fn frozen_target(
    db: &impl ModelConfiguration,
    config: &ModelConfig,
    server: Option<&ServerOpenAi>,
) -> AppResult<ModelTarget> {
    let credential = match config.provider {
        ModelProviderKind::CodexBridge => super::codex_bridge::id(db)?,
        ModelProviderKind::Antigravity => {
            if config.base_url != ANTIGRAVITY_BASE_URL {
                return Err(AppError::Validation("Antigravity 原生模型地址无效".into()));
            }
            String::new()
        }
        _ => {
            crate::models::endpoint::validate_endpoint(&config.base_url)?;
            configured_model_key(db, config, server)?
        }
    };
    Ok(ModelTarget {
        config: config.clone(),
        credential,
    })
}

pub(crate) fn configured_model_key(
    db: &impl ModelConfiguration,
    config: &ModelConfig,
    server: Option<&ServerOpenAi>,
) -> AppResult<String> {
    if config.source == ModelConfigSource::Server {
        let server = server.ok_or_else(|| {
            AppError::Validation("站点尚未启用 OpenAI 服务，请联系管理员或配置个人模型".into())
        })?;
        if config.provider != ModelProviderKind::OpenaiResponses
            || config.base_url != OPENAI_URL
            || config.model != configuration(db, Some(server))?.model
        {
            return Err(AppError::Validation(
                "站点 OpenAI 配置已变化，请重新加载".into(),
            ));
        }
        return Ok(server.credential.clone());
    }
    if db
        .model_key_binding()?
        .is_none_or(|binding| binding != model_key_binding(config.provider, &config.base_url))
    {
        return Err(AppError::Validation(
            "当前密钥不属于这个模型接口，请重新保存对应 API Key".into(),
        ));
    }
    db.model_credential()
}

/// Freeze credentials and their destination under the account lock; another device
/// may change its model settings while the model runs without the lock.
pub(super) fn frozen_credentials(
    db: &impl ModelConfiguration,
    server: Option<&ServerOpenAi>,
    config: &ModelConfig,
) -> AppResult<Option<String>> {
    match config.provider {
        ModelProviderKind::CodexBridge => Ok(Some(super::codex_bridge::id(db)?)),
        ModelProviderKind::Antigravity => {
            if config.base_url != ANTIGRAVITY_BASE_URL {
                return Err(AppError::Validation("Antigravity 原生模型地址无效".into()));
            }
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
    input: ModelConfigInput,
    services: &ModelServices,
) -> AppResult<ModelConfig> {
    let server = services.server.as_ref();
    let bridges = services.bridges.as_ref();
    if input.source == ModelConfigSource::Server {
        let server =
            server.ok_or_else(|| AppError::Validation("站点尚未启用 OpenAI 服务".into()))?;
        if input.provider != ModelProviderKind::OpenaiResponses
            || input.base_url != OPENAI_URL
            || input.api_key.is_some()
            || input.model.trim().is_empty()
        {
            return Err(AppError::Validation(
                "请选择站点模型，地址和密钥由管理员配置".into(),
            ));
        }
        let current = configuration(db, Some(server))?;
        if input.model != server.model
            && !(current.source == ModelConfigSource::Server && input.model == current.model)
        {
            let revision = db.revision()?;
            let catalog = server_models(db, services).await?;
            if db.revision()? != revision {
                return Err(AppError::Conflict(
                    "读取模型目录期间账号资料已变化，请刷新后重试".into(),
                ));
            }
            if !catalog.models.contains(&input.model) {
                return Err(AppError::Validation(
                    "此模型不在站点返回的文本模型目录中，请重新选择".into(),
                ));
            }
        }
        db.save_server_model(&input.model)?;
        return configuration(db, Some(server));
    }
    if input.provider == ModelProviderKind::CodexBridge {
        super::codex_bridge::save(db, &input.model, bridges)?;
        return configuration(db, server);
    }
    if input.provider == ModelProviderKind::Antigravity {
        if input.base_url.trim().trim_end_matches('/') != ANTIGRAVITY_BASE_URL {
            return Err(AppError::Validation(
                "Antigravity 原生模型地址必须为 antigravity://local".into(),
            ));
        }
        if input
            .api_key
            .as_deref()
            .is_some_and(|key| !key.trim().is_empty())
        {
            return Err(AppError::Validation(
                "Antigravity 原生模型无需且不能传入 API Key".into(),
            ));
        }
        let model = input.model.trim();
        if model.is_empty() {
            return Err(AppError::Validation("请选择 Antigravity 模型".into()));
        }
        if model.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(AppError::Validation(
                "模型名称不能包含空格或控制字符".into(),
            ));
        }
        let revision = db.revision()?;
        let status = antigravity_models(db, services).await?;
        if db.revision()? != revision {
            return Err(AppError::Conflict(
                "读取 Antigravity 模型目录期间账号资料已变化，请刷新后重试".into(),
            ));
        }
        if !status.available {
            let reason = status
                .error
                .as_deref()
                .unwrap_or("未检测到可用的本机 Antigravity CLI");
            return Err(AppError::Validation(format!(
                "当前环境不可用 Antigravity 原生模型：{reason}"
            )));
        }
        if !status.models.iter().any(|item| item.model == model) {
            return Err(AppError::Validation(
                "此模型不在当前本机 Antigravity 可用模型目录中，请刷新模型列表后重新选择".into(),
            ));
        }
        db.save_model_configuration(
            ModelProviderKind::Antigravity,
            ANTIGRAVITY_BASE_URL,
            model,
            None,
        )?;
        return configuration(db, server);
    }
    let previous = db.model_config()?;
    if previous.has_api_key
        && (input.provider != previous.provider
            || input.base_url.trim_end_matches('/') != previous.base_url.trim_end_matches('/'))
        && input
            .api_key
            .as_deref()
            .is_none_or(|key| key.trim().is_empty())
    {
        return Err(AppError::Validation(
            "切换模型接口或地址时，请填写对应 API Key".into(),
        ));
    }
    db.save_model_configuration(
        input.provider,
        &input.base_url,
        &input.model,
        input.api_key.as_deref(),
    )?;
    configuration(db, server)
}
#[cfg(test)]
#[path = "model_settings_tests.rs"]
mod concurrency_tests;
#[cfg(test)]
mod tests {
    use super::*;

    fn server() -> ServerOpenAi {
        ServerOpenAi::new("shared-fixture".into(), "site-secret-never-export".into()).unwrap()
    }

    struct ReadOnlyModel;
    impl ModelConfiguration for ReadOnlyModel {
        fn model_config(&self) -> AppResult<ModelConfig> {
            Ok(ModelConfig {
                provider: ModelProviderKind::OpenaiChat,
                base_url: "https://example.test/v1".into(),
                model: "chosen".into(),
                has_api_key: false,
                source: ModelConfigSource::Account,
                server_model: None,
            })
        }
        fn model_source(&self) -> AppResult<Option<String>> {
            Ok(Some("account".into()))
        }
        fn selected_server_model(&self) -> AppResult<Option<String>> {
            Ok(None)
        }
        fn model_key_binding(&self) -> AppResult<Option<String>> {
            Ok(None)
        }
        fn model_credential(&self) -> AppResult<String> {
            Err(AppError::Validation("no credential".into()))
        }
        fn bridge_id(&self) -> AppResult<Option<String>> {
            Ok(None)
        }
    }
    #[test]
    fn configuration_uses_a_read_only_port_without_database_or_mutation_capabilities() {
        let server = ServerOpenAi::new("site-model".into(), "site-key".into()).unwrap();
        let result = configuration(&ReadOnlyModel, Some(&server)).unwrap();
        assert_eq!(result.model, "chosen");
        assert_eq!(result.source, ModelConfigSource::Account);
        assert_eq!(result.server_model.as_deref(), Some("site-model"));
        assert!(!result.has_api_key);
    }

    #[test]
    fn removing_a_site_key_is_rejected_without_deleting_the_saved_personal_credential() {
        let db = Database::test();
        db.save_model_configuration(
            ModelProviderKind::OpenaiResponses,
            OPENAI_URL,
            "personal",
            Some("personal-key"),
        )
        .unwrap();
        let server = ServerOpenAi::new("site-model".into(), "site-key".into()).unwrap();
        db.save_server_model("site-model").unwrap();
        assert!(delete_key(&db, Some(&server)).is_err());
        assert_eq!(db.model_credential().unwrap(), "personal-key");
        db.save_model_configuration(
            ModelProviderKind::OpenaiResponses,
            OPENAI_URL,
            "personal",
            None,
        )
        .unwrap();
        assert!(!delete_key(&db, Some(&server)).unwrap().has_api_key);
        assert!(db.model_credential().is_err());
    }

    #[test]
    fn shared_model_defaults_are_read_only_and_do_not_replace_personal_destinations() {
        crate::secrets::use_test_master_key();
        let a = Database::test();
        let b = Database::test();
        let server = server();
        let revision = a.revision().unwrap();
        for db in [&a, &b] {
            let config = configuration(db, Some(&server)).unwrap();
            assert_eq!(config.source, ModelConfigSource::Server);
            assert_eq!(config.base_url, OPENAI_URL);
            assert_eq!(
                configured_model_key(db, &config, Some(&server)).unwrap(),
                server.credential
            );
            assert!(db.setting("model.source").unwrap().is_none());
            assert!(db.setting("secret.model").unwrap().is_none());
            let exported = serde_json::to_string(&db.export_sync_data().unwrap()).unwrap();
            assert!(!exported.contains(&server.credential));
            assert!(!serde_json::to_string(&config)
                .unwrap()
                .contains(&server.credential));
        }
        assert_eq!(a.revision().unwrap(), revision);
        a.save_model_configuration(
            ModelProviderKind::OpenaiChat,
            "https://personal.example.test/v1",
            "personal",
            Some("personal-secret"),
        )
        .unwrap();
        let personal = configuration(&a, Some(&server)).unwrap();
        assert_eq!(personal.source, ModelConfigSource::Account);
        assert_eq!(
            configured_model_key(&a, &personal, Some(&server)).unwrap(),
            "personal-secret"
        );
        // Older settings without an explicit source now use the site default,
        // while the personal credential remains available for an explicit opt-out.
        a.delete_setting("model.source").unwrap();
        assert_eq!(
            configuration(&a, Some(&server)).unwrap().source,
            ModelConfigSource::Server
        );
        assert_eq!(a.model_credential().unwrap(), "personal-secret");
        a.set_setting("model.source", "account").unwrap();
        // Losing a personal key never silently switches its billing to the site.
        a.remove_model_credential().unwrap();
        assert!(!configuration(&a, Some(&server)).unwrap().has_api_key);
        assert_eq!(
            configuration(&b, Some(&server)).unwrap().source,
            ModelConfigSource::Server
        );
        assert!(!configuration(&b, None).unwrap().has_api_key);
    }

    #[tokio::test]
    async fn shared_selection_rejects_redirection_and_disabled_service_without_writes() {
        let db = Database::test();
        let server = server();
        let model_services = services(Some(self::server()));
        let _lock = db.lock_account().unwrap();
        let input = || ModelConfigInput {
            source: ModelConfigSource::Server,
            provider: ModelProviderKind::OpenaiResponses,
            base_url: OPENAI_URL.into(),
            model: server.model.clone(),
            api_key: None,
        };
        let revision = db.revision().unwrap();
        assert!(save(&db, input(), &services(None)).await.is_err());
        for change in 0..4 {
            let mut request = input();
            match change {
                0 => request.base_url = "https://untrusted.example.test/v1".into(),
                1 => request.model = "arbitrary-model".into(),
                2 => request.provider = ModelProviderKind::OpenaiChat,
                _ => request.api_key = Some("supplied-key".into()),
            }
            assert!(save(&db, request, &model_services).await.is_err());
        }
        assert_eq!(db.revision().unwrap(), revision);
        let selected = save(&db, input(), &model_services).await.unwrap();
        let mut redirected = selected.clone();
        redirected.base_url = "https://untrusted.example.test/v1".into();
        assert!(configured_model_key(&db, &redirected, Some(&server)).is_err());
        let disabled = configuration(&db, None).unwrap();
        assert_eq!(disabled.source, ModelConfigSource::Server);
        assert!(!disabled.has_api_key);
        assert!(configured_model_key(&db, &disabled, None).is_err());
        assert!(db.setting("secret.model").unwrap().is_none());
        // Source preference is stored in account settings, but stays out of personal backups.
        assert_eq!(
            db.setting("model.source").unwrap().as_deref(),
            Some("server")
        );
        assert!(!serde_json::to_string(&db.export_sync_data().unwrap())
            .unwrap()
            .contains("model.source"));
    }

    #[tokio::test]
    async fn catalog_choices_are_account_scoped_persistent_and_atomic() {
        crate::secrets::use_test_master_key();
        let account = crate::db::TestAccount::new();
        let db = account.open();
        let other = Database::test();
        let services = services(Some(server()));
        let input = |name: &str| ModelConfigInput {
            source: ModelConfigSource::Server,
            provider: ModelProviderKind::OpenaiResponses,
            base_url: OPENAI_URL.into(),
            model: name.into(),
            api_key: None,
        };
        {
            let _lock = db.lock_account().unwrap();
            let revision = db.revision().unwrap();
            let catalog = server_models(&db, &services).await.unwrap();
            assert_eq!(catalog.models, ["catalog-fixture", "catalog-second"]);
            assert_eq!(db.revision().unwrap(), revision);
            let selected = save(&db, input("catalog-fixture"), &services)
                .await
                .unwrap();
            assert_eq!(selected.model, "catalog-fixture");
            assert_eq!(
                configured_model_key(&db, &selected, services.server.as_ref()).unwrap(),
                "site-secret-never-export"
            );
            assert_eq!(
                configuration(&other, services.server.as_ref())
                    .unwrap()
                    .model,
                "shared-fixture"
            );
        }
        drop(db);
        let db = account.open();
        assert_eq!(
            configuration(&db, services.server.as_ref()).unwrap().model,
            "catalog-fixture"
        );
        assert!(!serde_json::to_string(&db.export_sync_data().unwrap())
            .unwrap()
            .contains("model.server_name"));
        db.save_model_configuration(
            ModelProviderKind::OpenaiChat,
            "https://personal.example.test/v1",
            "personal",
            Some("personal-secret"),
        )
        .unwrap();
        crate::db::fail_inserts_when(
            &account.connection(),
            "settings",
            "NEW.key = 'model.server_name'",
            "site selection write failed",
        );
        let _lock = db.lock_account().unwrap();
        assert!(save(&db, input("shared-fixture"), &services).await.is_err());
        let unchanged = configuration(&db, services.server.as_ref()).unwrap();
        assert_eq!(unchanged.source, ModelConfigSource::Account);
        assert_eq!(unchanged.model, "personal");
        assert_eq!(
            db.setting("model.server_name").unwrap().as_deref(),
            Some("catalog-fixture")
        );
        assert_eq!(db.model_credential().unwrap(), "personal-secret");
    }

    struct UnavailableCatalog;
    #[async_trait::async_trait]
    impl ModelCatalog for UnavailableCatalog {
        async fn list(&self, _: &str) -> AppResult<Vec<String>> {
            Err(AppError::Model("catalog unavailable".into()))
        }
        async fn list_provider(
            &self,
            _: CatalogProtocol,
            _: &str,
            _: &str,
        ) -> AppResult<Vec<String>> {
            Err(AppError::Model("provider catalog unavailable".into()))
        }
    }
    #[tokio::test]
    async fn unavailable_catalog_preserves_current_choice_and_allows_the_site_default() {
        let db = Database::test();
        let mut services = services(Some(server()));
        db.save_server_model("saved-choice").unwrap();
        services.catalog = std::sync::Arc::new(UnavailableCatalog);
        let input = |name: &str| ModelConfigInput {
            source: ModelConfigSource::Server,
            provider: ModelProviderKind::OpenaiResponses,
            base_url: OPENAI_URL.into(),
            model: name.into(),
            api_key: None,
        };
        let _lock = db.lock_account().unwrap();
        let before = db.revision().unwrap();
        assert!(server_models(&db, &services).await.is_err());
        assert!(save(&db, input("new-choice"), &services).await.is_err());
        assert_eq!(db.revision().unwrap(), before);
        assert_eq!(
            save(&db, input("saved-choice"), &services)
                .await
                .unwrap()
                .model,
            "saved-choice"
        );
        assert_eq!(
            save(&db, input("shared-fixture"), &services)
                .await
                .unwrap()
                .model,
            "shared-fixture"
        );
    }

    struct TestCatalog;
    #[async_trait::async_trait]
    impl ModelCatalog for TestCatalog {
        async fn list(&self, key: &str) -> AppResult<Vec<String>> {
            assert_eq!(key, "site-secret-never-export");
            Ok(vec!["catalog-fixture".into(), "catalog-second".into()])
        }
        async fn list_provider(
            &self,
            protocol: CatalogProtocol,
            base_url: &str,
            key: &str,
        ) -> AppResult<Vec<String>> {
            assert_ne!(key, "site-secret-never-export");
            let tag = match protocol {
                CatalogProtocol::Openai => "openai",
                CatalogProtocol::Anthropic => "anthropic",
            };
            Ok(vec![format!("{tag}:{base_url}:{key}")])
        }
    }
    struct TestAntigravity {
        status: AntigravityStatus,
    }
    #[async_trait::async_trait]
    impl AntigravityRuntime for TestAntigravity {
        async fn status(&self) -> AntigravityStatus {
            self.status.clone()
        }
    }
    fn antigravity_fixture_status() -> AntigravityStatus {
        AntigravityStatus {
            available: true,
            default_model: Some("gemini-4-neon-high".into()),
            models: vec![
                crate::models::connection::AntigravityModel {
                    model: "gemini-4-neon-high".into(),
                    display_name: "Gemini 4 Neon (High)".into(),
                    is_default: true,
                },
                crate::models::connection::AntigravityModel {
                    model: "claude-opus-5-5-high".into(),
                    display_name: "Claude Opus 5.5 (High)".into(),
                    is_default: false,
                },
            ],
            error: None,
        }
    }
    fn services(server: Option<ServerOpenAi>) -> ModelServices {
        ModelServices {
            server,
            connector: std::sync::Arc::new(SharedConnector),
            bridges: std::sync::Arc::new(crate::ai::management::BridgeRegistryAdapter),
            catalog: std::sync::Arc::new(TestCatalog),
            antigravity: std::sync::Arc::new(TestAntigravity {
                status: antigravity_fixture_status(),
            }),
        }
    }

    struct SharedConnector;
    #[async_trait::async_trait]
    impl ModelConnector for SharedConnector {
        async fn test(&self, target: ModelTarget) -> AppResult<ModelConnectionTest> {
            assert_eq!(target.config.base_url, OPENAI_URL);
            assert_eq!(target.config.provider, ModelProviderKind::OpenaiResponses);
            assert_eq!(target.credential, "site-secret-never-export");
            Ok(ModelConnectionTest {
                ok: true,
                model: target.config.model,
                latency_ms: 1,
            })
        }
    }

    #[tokio::test]
    async fn shared_connection_uses_injected_secret_and_disabled_service_never_calls_connector() {
        let db = Database::test();
        let server = server();
        let _lock = db.lock_account().unwrap();
        assert!(
            test_connection(&db, &SharedConnector, Some(&server))
                .await
                .unwrap()
                .ok
        );
        db.set_setting("model.source", "server").unwrap();
        assert!(test_connection(&db, &SharedConnector, None).await.is_err());
        assert!(ServerOpenAi::new("".into(), "key".into()).is_err());
        assert!(ServerOpenAi::new("model".into(), "key\nheader".into()).is_err());
    }

    #[test]
    fn missing_or_mismatched_key_binding_is_rejected_before_reading_credentials() {
        let db = Database::test();
        let config = ModelConfig {
            source: ModelConfigSource::Account,
            server_model: None,
            provider: ModelProviderKind::Anthropic,
            base_url: "https://api.anthropic.com/v1".into(),
            model: "fixture".into(),
            has_api_key: true,
        };
        for binding in [
            None,
            Some(model_key_binding(
                ModelProviderKind::OpenaiResponses,
                "https://api.openai.com/v1/",
            )),
        ] {
            if let Some(binding) = binding {
                db.set_setting("model.key_binding", &binding).unwrap();
            }
            assert!(configured_model_key(&db, &config, None)
                .unwrap_err()
                .to_string()
                .contains("当前密钥不属于"));
        }
    }

    #[tokio::test]
    async fn account_catalog_uses_supplied_or_bound_key_without_leaking_or_falling_back_to_site() {
        crate::secrets::use_test_master_key();
        let db = Database::test();
        let services = services(Some(server()));
        db.save_model_configuration(
            ModelProviderKind::OpenaiResponses,
            OPENAI_URL,
            "gpt-5.4",
            Some("personal-saved-key"),
        )
        .unwrap();
        let revision = db.revision().unwrap();
        let _lock = db.lock_account().unwrap();

        // Bound saved key works for matching provider and URL.
        let saved = account_models(
            &db,
            AccountModelCatalogInput {
                provider: ModelProviderKind::OpenaiResponses,
                base_url: "https://api.openai.com/v1/".into(),
                api_key: None,
            },
            &services,
        )
        .await
        .unwrap();
        assert_eq!(
            saved.models,
            ["openai:https://api.openai.com/v1:personal-saved-key"]
        );

        // Changing destination or provider without supplying a new key is rejected.
        for (provider, url) in [
            (ModelProviderKind::OpenaiChat, OPENAI_URL),
            (
                ModelProviderKind::OpenaiResponses,
                "https://other.example.test/v1",
            ),
        ] {
            let error = account_models(
                &db,
                AccountModelCatalogInput {
                    provider,
                    base_url: url.into(),
                    api_key: None,
                },
                &services,
            )
            .await
            .unwrap_err()
            .to_string();
            assert!(error.contains("填写对应 API Key"));
        }

        // Unsaved draft key works without mutating account revision or stored secret.
        let draft = account_models(
            &db,
            AccountModelCatalogInput {
                provider: ModelProviderKind::Anthropic,
                base_url: "https://api.anthropic.com/v1".into(),
                api_key: Some("  draft-anthropic-key  ".into()),
            },
            &services,
        )
        .await
        .unwrap();
        assert_eq!(
            draft.models,
            ["anthropic:https://api.anthropic.com/v1:draft-anthropic-key"]
        );
        assert_eq!(db.revision().unwrap(), revision);
        assert_eq!(db.model_credential().unwrap(), "personal-saved-key");

        // Header-injecting keys and non-native providers are rejected.
        assert!(account_models(
            &db,
            AccountModelCatalogInput {
                provider: ModelProviderKind::OpenaiResponses,
                base_url: OPENAI_URL.into(),
                api_key: Some("bad\nkey".into()),
            },
            &services,
        )
        .await
        .is_err());
        assert!(account_models(
            &db,
            AccountModelCatalogInput {
                provider: ModelProviderKind::CodexBridge,
                base_url: "codex://bridge".into(),
                api_key: Some("key".into()),
            },
            &services,
        )
        .await
        .is_err());
        assert!(account_models(
            &db,
            AccountModelCatalogInput {
                provider: ModelProviderKind::Antigravity,
                base_url: ANTIGRAVITY_BASE_URL.into(),
                api_key: None,
            },
            &services,
        )
        .await
        .is_err());
    }

    struct AntigravityConnector;
    #[async_trait::async_trait]
    impl ModelConnector for AntigravityConnector {
        async fn test(&self, target: ModelTarget) -> AppResult<ModelConnectionTest> {
            assert_eq!(target.config.provider, ModelProviderKind::Antigravity);
            assert_eq!(target.config.base_url, ANTIGRAVITY_BASE_URL);
            assert!(target.credential.is_empty());
            Ok(ModelConnectionTest {
                ok: true,
                model: target.config.model,
                latency_ms: 2,
            })
        }
    }

    #[tokio::test]
    async fn antigravity_save_validates_catalog_rejects_bad_inputs_and_tests_without_secret() {
        let db = Database::test();
        let services = services(None);
        let _lock = db.lock_account().unwrap();

        let make_input = || ModelConfigInput {
            source: ModelConfigSource::Account,
            provider: ModelProviderKind::Antigravity,
            base_url: ANTIGRAVITY_BASE_URL.into(),
            model: "claude-opus-5-5-high".into(),
            api_key: None,
        };

        // Reject invalid base URL, non-empty apiKey, and unknown model without mutating account.
        let before = db.revision().unwrap();
        for case in 0..3 {
            let mut bad = make_input();
            match case {
                0 => bad.base_url = "https://example.test/v1".into(),
                1 => bad.api_key = Some("sk-not-allowed".into()),
                _ => bad.model = "unknown-antigravity-model".into(),
            }
            assert!(save(&db, bad, &services).await.is_err());
        }
        assert_eq!(db.revision().unwrap(), before);
        assert!(db.setting("secret.model").unwrap().is_none());

        // Unavailable runtime rejects cleanly.
        let mut unavailable = self::services(None);
        unavailable.antigravity = std::sync::Arc::new(TestAntigravity {
            status: AntigravityStatus {
                available: false,
                default_model: None,
                models: Vec::new(),
                error: Some("未安装 agy".into()),
            },
        });
        assert!(save(&db, make_input(), &unavailable)
            .await
            .unwrap_err()
            .to_string()
            .contains("未安装 agy"));

        // Valid save succeeds without writing secret.model and passes connection test.
        let saved = save(&db, make_input(), &services).await.unwrap();
        assert_eq!(saved.provider, ModelProviderKind::Antigravity);
        assert_eq!(saved.base_url, ANTIGRAVITY_BASE_URL);
        assert_eq!(saved.model, "claude-opus-5-5-high");
        assert!(saved.has_api_key);
        assert!(db.setting("secret.model").unwrap().is_none());

        let tested = test_connection(&db, &AntigravityConnector, None)
            .await
            .unwrap();
        assert!(tested.ok);
        assert_eq!(tested.model, "claude-opus-5-5-high");

        assert_eq!(frozen_credentials(&db, None, &saved).unwrap(), None);
        let mut tampered = saved.clone();
        tampered.base_url = "https://example.test/v1".into();
        assert!(frozen_credentials(&db, None, &tampered).is_err());
    }

    #[test]
    fn antigravity_default_model_applies_only_without_saved_source_or_site_openai() {
        let db = Database::test();
        let default_model = parse_antigravity_default_model(Some("  gemini-4-neon-high  "));
        assert_eq!(default_model.as_deref(), Some("gemini-4-neon-high"));
        assert!(parse_antigravity_default_model(Some("   ")).is_none());
        assert!(parse_antigravity_default_model(Some("bad model")).is_none());

        // No saved model.source and no site OpenAI -> uses Antigravity default.
        let fallback =
            configuration_with_antigravity_default(&db, None, default_model.clone()).unwrap();
        assert_eq!(fallback.source, ModelConfigSource::Account);
        assert_eq!(fallback.provider, ModelProviderKind::Antigravity);
        assert_eq!(fallback.base_url, ANTIGRAVITY_BASE_URL);
        assert_eq!(fallback.model, "gemini-4-neon-high");
        assert!(fallback.has_api_key);

        // Site OpenAI takes precedence over MARIO_ANTIGRAVITY_DEFAULT_MODEL.
        let site = server();
        let with_site =
            configuration_with_antigravity_default(&db, Some(&site), default_model.clone())
                .unwrap();
        assert_eq!(with_site.source, ModelConfigSource::Server);
        assert_eq!(with_site.provider, ModelProviderKind::OpenaiResponses);

        // Explicit saved personal model takes precedence over MARIO_ANTIGRAVITY_DEFAULT_MODEL.
        db.save_model_configuration(
            ModelProviderKind::OpenaiChat,
            "https://personal.example.test/v1",
            "personal-model",
            None,
        )
        .unwrap();
        let explicit = configuration_with_antigravity_default(&db, None, default_model).unwrap();
        assert_eq!(explicit.provider, ModelProviderKind::OpenaiChat);
        assert_eq!(explicit.model, "personal-model");
        assert!(!explicit.has_api_key);
    }
}
