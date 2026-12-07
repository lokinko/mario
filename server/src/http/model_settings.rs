//! AI model connections.
use super::context::ModelSettingsContext;
use crate::application::model_settings;
use crate::models::connection::{
    AccountModelCatalog, AccountModelCatalogInput, AntigravityStatus, ModelConfig,
    ModelConfigInput, ModelConnectionTest,
};
use crate::AppResult;
use axum::{
    routing::{get, post},
    Json, Router,
};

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
}

async fn model_config(state: ModelSettingsContext) -> AppResult<Json<ModelConfig>> {
    Ok(Json(model_settings::configuration(
        state.account(),
        state.services().server.as_ref(),
    )?))
}

async fn save_model_config(
    state: ModelSettingsContext,
    Json(input): Json<ModelConfigInput>,
) -> AppResult<Json<ModelConfig>> {
    Ok(Json(
        model_settings::save(state.account(), input, state.services()).await?,
    ))
}

async fn server_models(
    state: ModelSettingsContext,
) -> AppResult<Json<crate::models::connection::ServerModelCatalog>> {
    Ok(Json(
        model_settings::server_models(state.account(), state.services()).await?,
    ))
}

async fn account_models(
    state: ModelSettingsContext,
    Json(input): Json<AccountModelCatalogInput>,
) -> AppResult<Json<AccountModelCatalog>> {
    Ok(Json(
        model_settings::account_models(state.account(), input, state.services()).await?,
    ))
}

async fn antigravity_models(state: ModelSettingsContext) -> AppResult<Json<AntigravityStatus>> {
    Ok(Json(
        model_settings::antigravity_models(state.account(), state.services()).await?,
    ))
}

async fn test_model_config(state: ModelSettingsContext) -> AppResult<Json<ModelConnectionTest>> {
    Ok(Json(
        model_settings::test_connection(
            state.account(),
            state.services().connector.as_ref(),
            state.services().server.as_ref(),
        )
        .await?,
    ))
}

async fn delete_model_key(state: ModelSettingsContext) -> AppResult<Json<ModelConfig>> {
    Ok(Json(model_settings::delete_key(
        state.account(),
        state.services().server.as_ref(),
    )?))
}
