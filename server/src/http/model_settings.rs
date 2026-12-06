//! AI model connections and analysis presets.
use super::context::ModelSettingsContext;
use crate::models::analysis::AnalysisSettings;
use crate::models::connection::{
    AccountModelCatalog, AccountModelCatalogInput, AntigravityStatus, ModelConfig,
    ModelConfigInput, ModelConnectionTest, ServerModelCatalog,
};
use crate::{application::model_settings, ports::ai_records::AnalysisPresets};
use axum::routing::{get, post};
use axum::{Json, Router};
pub(super) fn router() -> Router {
    Router::new()
        .route(
            "/api/model-config",
            get(model_config).put(save_model_config),
        )
        .route("/api/model-config/test", post(test_model_config))
        .route(
            "/api/model-config/models",
            get(server_models).post(account_models),
        )
        .route("/api/model-config/antigravity", get(antigravity_models))
        .route("/api/model-key", axum::routing::delete(delete_model_key))
        .route(
            "/api/analysis-settings",
            get(analysis_settings).put(save_analysis_settings),
        )
}
handlers! {
    model_config(s: ModelSettingsContext) -> ModelConfig => model_settings::configuration(s.account(), s.services().server.as_ref())?;
    save_model_config(s: ModelSettingsContext, Json(i): Json<ModelConfigInput>) -> ModelConfig => model_settings::save(s.account(), i, s.services()).await?;
    server_models(s: ModelSettingsContext) -> ServerModelCatalog => model_settings::server_models(s.account(), s.services()).await?;
    account_models(s: ModelSettingsContext, Json(i): Json<AccountModelCatalogInput>) -> AccountModelCatalog => model_settings::account_models(s.account(), i, s.services()).await?;
    antigravity_models(s: ModelSettingsContext) -> AntigravityStatus => model_settings::antigravity_models(s.account(), s.services()).await?;
    test_model_config(s: ModelSettingsContext) -> ModelConnectionTest => model_settings::test_connection(s.account(), s.services().connector.as_ref(), s.services().server.as_ref()).await?;
    delete_model_key(s: ModelSettingsContext) -> ModelConfig => model_settings::delete_key(s.account(), s.services().server.as_ref())?;
    analysis_settings(s: ModelSettingsContext) -> AnalysisSettings => s.presets().analysis_settings()?;
    save_analysis_settings(s: ModelSettingsContext, Json(v): Json<AnalysisSettings>) -> AnalysisSettings => s.presets().save_analysis_settings(v)?;
}
