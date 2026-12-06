use super::{antigravity, bridge, ChatMessage, ModelProvider, NativeModelProvider};
use crate::models::connection::{
    AntigravityStatus, BridgePairing, CodexBridgeStatus, ModelConnectionTest,
};
use crate::models::provider::{ModelProviderKind, ModelTarget};
use crate::ports::model::{AntigravityRuntime, BridgeRegistry, ModelConnector};
use crate::AppResult;
pub(crate) struct ModelConnectorAdapter;
#[async_trait::async_trait]
impl ModelConnector for ModelConnectorAdapter {
    async fn test(&self, target: ModelTarget) -> AppResult<ModelConnectionTest> {
        let config = target.config;
        let provider: Box<dyn ModelProvider> = match config.provider {
            ModelProviderKind::CodexBridge => Box::new(bridge::BridgeProvider::new(
                target.credential,
                config.model.clone(),
            )),
            ModelProviderKind::Antigravity => {
                Box::new(antigravity::AntigravityProvider::new(config.model.clone())?)
            }
            _ => Box::new(NativeModelProvider::new(
                config.provider,
                config.base_url,
                config.model.clone(),
                target.credential,
            )?),
        };
        let started = std::time::Instant::now();
        provider
            .complete(vec![
                ChatMessage::system("这是连接测试。"),
                ChatMessage::user("请只回复 OK"),
            ])
            .await?;
        Ok(ModelConnectionTest {
            ok: true,
            model: config.model,
            latency_ms: started.elapsed().as_millis(),
        })
    }
}
pub(crate) struct BridgeRegistryAdapter;
#[async_trait::async_trait]
impl BridgeRegistry for BridgeRegistryAdapter {
    fn status(&self, id: Option<&str>) -> CodexBridgeStatus {
        id.map(bridge::status).unwrap_or_default()
    }
    fn create(&self) -> AppResult<BridgePairing> {
        let (id, code) = bridge::create()?;
        Ok(BridgePairing { id, code })
    }
    fn revoke(&self, id: &str) {
        bridge::revoke(id);
    }
    async fn start_oauth(&self, id: &str, new_account: bool) -> AppResult<String> {
        bridge::start_oauth(id, new_account).await
    }
}

pub(crate) struct AntigravityRuntimeAdapter;
#[async_trait::async_trait]
impl AntigravityRuntime for AntigravityRuntimeAdapter {
    async fn status(&self) -> AntigravityStatus {
        antigravity::status().await
    }
}
