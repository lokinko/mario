//! Pairing belongs to the authenticated account, never to caller-supplied model URLs.
use crate::models::connection::{CodexBridgeStatus, ModelConfig};
use crate::models::provider::ModelProviderKind;
use crate::ports::ai_account::{ModelConfiguration, ModelSettingsStore};
use crate::{ports::model::BridgeRegistry, AppError, AppResult};
pub(crate) fn id(db: &impl ModelConfiguration) -> AppResult<String> {
    db.bridge_id()?
        .ok_or_else(|| AppError::Validation("请先配对本机 ChatGPT 桥接".into()))
}
pub(crate) fn status(
    db: &impl ModelConfiguration,
    bridges: &dyn BridgeRegistry,
) -> AppResult<CodexBridgeStatus> {
    Ok(bridges.status(db.bridge_id()?.as_deref()))
}
pub(crate) fn pair(
    db: &impl ModelSettingsStore,
    bridges: &dyn BridgeRegistry,
) -> AppResult<String> {
    let pairing = bridges.create()?;
    if let Err(error) = (|| {
        if let Some(old) = db.bridge_id()? {
            bridges.revoke(&old);
        }
        db.set_bridge_id(&pairing.id)
    })() {
        bridges.revoke(&pairing.id);
        return Err(error);
    }
    Ok(pairing.code)
}
pub(crate) fn revoke(db: &impl ModelSettingsStore, bridges: &dyn BridgeRegistry) -> AppResult<()> {
    if let Some(id) = db.bridge_id()? {
        bridges.revoke(&id);
    }
    db.clear_bridge_id()
}
pub(crate) fn enable(
    db: &impl ModelSettingsStore,
    bridges: &dyn BridgeRegistry,
) -> AppResult<ModelConfig> {
    let state = status(db, bridges)?;
    reject!(!state.online, "请先在本机启动桥接，待显示在线后再启用");
    reject!(
        state.auth_required,
        "请先在设置中点击“跳转 ChatGPT OAuth 登录”完成本机授权"
    );
    let previous = db.model_config()?;
    let selected = if previous.provider == ModelProviderKind::CodexBridge
        && state
            .models
            .iter()
            .any(|entry| entry.model == previous.model)
    {
        previous.model.as_str()
    } else {
        state.model.as_deref().unwrap_or_default()
    };
    save(db, selected, bridges)
}
pub(crate) async fn start_oauth(
    db: &impl ModelConfiguration,
    bridges: &dyn BridgeRegistry,
    new_account: bool,
) -> AppResult<String> {
    let bridge_id = id(db)?;
    bridges.start_oauth(&bridge_id, new_account).await
}
pub(crate) fn save(
    db: &impl ModelSettingsStore,
    model: &str,
    bridges: &dyn BridgeRegistry,
) -> AppResult<ModelConfig> {
    let state = status(db, bridges)?;
    reject!(!state.online, "本机桥接不在线，请重新连接");
    reject!(
        !state.models.iter().any(|entry| entry.model == model),
        "此模型不在本机 ChatGPT 桥接返回的模型列表中，请重新选择"
    );
    db.save_model_configuration(
        ModelProviderKind::CodexBridge,
        "codex://bridge",
        model,
        None,
    )?;
    db.model_config()
}
