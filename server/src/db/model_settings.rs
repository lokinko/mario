//! AI model destinations, bound credentials and analysis presets.
use super::settings::ai::AiSetting;
use crate::models::analysis::AnalysisSettings;
use crate::models::provider::{model_key_binding, ModelProviderKind, ANTIGRAVITY_BASE_URL};
use crate::storage::{params, OptionalRow};
use crate::{db::Database, models::connection::ModelConfig, AppError, AppResult};
impl Database {
    pub fn analysis_settings(&self) -> AppResult<AnalysisSettings> {
        let settings = self
            .ai_setting(AiSetting::Presets)?
            .map(|value| serde_json::from_str(&value).map_err(AppError::from))
            .unwrap_or_else(|| Ok(AnalysisSettings::default()))?;
        Ok(normalize_analysis_settings(settings))
    }
    pub fn save_analysis_settings(
        &self,
        settings: AnalysisSettings,
    ) -> AppResult<AnalysisSettings> {
        reject!(
            settings.workflow != crate::models::analysis::ANALYSIS_WORKFLOW,
            "分析方式无效"
        );
        let settings = normalize_analysis_settings(settings);
        self.set_ai_setting(AiSetting::Presets, &serde_json::to_string(&settings)?)?;
        Ok(settings)
    }
    pub fn model_config(&self) -> AppResult<ModelConfig> {
        let has_key = self.model_secret().is_ok();
        let conn = self.conn()?;
        let value = |key: AiSetting, fallback: &str| -> AppResult<String> {
            Ok(conn
                .query_row(
                    "SELECT value FROM settings WHERE key=$1",
                    [key.key()],
                    |row| row.get(0),
                )
                .optional()?
                .unwrap_or_else(|| fallback.into()))
        };
        let provider: ModelProviderKind = value(
            AiSetting::Provider,
            ModelProviderKind::OpenaiResponses.as_str(),
        )?
        .parse()?;
        Ok(ModelConfig {
            source: if value(AiSetting::Source, "account")? == "server" {
                crate::models::connection::ModelConfigSource::Server
            } else {
                crate::models::connection::ModelConfigSource::Account
            },
            server_model: None,
            provider,
            base_url: value(AiSetting::BaseUrl, "https://api.openai.com/v1")?,
            model: value(AiSetting::ModelName, "gpt-4.1-mini")?,
            has_api_key: match provider {
                ModelProviderKind::CodexBridge => !value(AiSetting::Bridge, "")?.is_empty(),
                ModelProviderKind::Antigravity => true,
                _ => has_key,
            },
        })
    }
    /// Replaces the model destination and, when given, its credential in one transaction, so a
    /// failed save leaves the previous configuration and key binding intact.
    pub fn save_model_configuration(
        &self,
        provider: ModelProviderKind,
        base_url: &str,
        model: &str,
        api_key: Option<&str>,
    ) -> AppResult<()> {
        match provider {
            ModelProviderKind::CodexBridge if base_url != "codex://bridge" => {
                return Err(AppError::Validation("桥接地址无效".into()));
            }
            ModelProviderKind::CodexBridge => {}
            ModelProviderKind::Antigravity if base_url != ANTIGRAVITY_BASE_URL => {
                return Err(AppError::Validation("Antigravity 原生模型地址无效".into()));
            }
            ModelProviderKind::Antigravity => {
                if api_key.is_some() {
                    return Err(AppError::Validation(
                        "Antigravity 原生模型无需且不能保存 API Key".into(),
                    ));
                }
            }
            _ => crate::models::endpoint::validate_endpoint(base_url)?,
        }
        let model = model.trim();
        reject!(model.is_empty(), "请填写模型名称");
        reject!(
            model.chars().any(|c| c.is_whitespace() || c.is_control()),
            "模型名称不能包含空格或控制字符"
        );
        let base_url = base_url.trim_end_matches('/');
        let credential = match api_key {
            Some(key) => Some((
                self.encrypt_model_secret(key)?,
                model_key_binding(provider, base_url),
            )),
            None => None,
        };
        let mut writes = vec![
            (AiSetting::Source, "account".to_string()),
            (AiSetting::Provider, provider.as_str().to_string()),
            (AiSetting::BaseUrl, base_url.to_string()),
            (AiSetting::ModelName, model.to_string()),
        ];
        if let Some((secret, binding)) = credential {
            writes.push((AiSetting::ModelCredential, secret));
            writes.push((AiSetting::KeyBinding, binding));
        }
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        for (key, value) in &writes {
            tx.execute("INSERT INTO settings (key,value) VALUES ($1,$2) ON CONFLICT(key) DO UPDATE SET value=excluded.value", params![key.key(), value.as_str()])?;
        }
        tx.commit()?;
        Ok(())
    }
    /// The site selection is independent from the saved personal connection and secret.
    pub fn save_server_model(&self, model: &str) -> AppResult<()> {
        reject!(model.trim().is_empty(), "请选择站点模型");
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        for (key, value) in [
            (AiSetting::Source, "server"),
            (AiSetting::ServerModel, model),
        ] {
            tx.execute("INSERT INTO settings (key,value) VALUES ($1,$2) ON CONFLICT(key) DO UPDATE SET value=excluded.value", params![key.key(), value])?;
        }
        tx.commit()?;
        Ok(())
    }
}
fn normalize_analysis_settings(mut settings: AnalysisSettings) -> AnalysisSettings {
    settings.workflow = crate::models::analysis::ANALYSIS_WORKFLOW.into();
    settings
}
