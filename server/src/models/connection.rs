//! AI model configuration and local bridge contracts.
use super::provider::ModelProviderKind;
ke! {
    #[derive(Default)] pub enum ModelConfigSource { #[default] Account, Server }
    pub enum BridgeMode { Chatgpt }
}
dto! {
    pub struct ModelConfig { pub provider: ModelProviderKind, pub base_url: String, pub model: String, pub has_api_key: bool, #[serde(default)] pub source: ModelConfigSource, #[serde(default, skip_serializing_if = "Option::is_none")] pub server_model: Option<String> }
    pub struct ServerModelCatalog { pub models: Vec<String>, pub default_model: String }
    pub struct AccountModelCatalogInput { pub provider: ModelProviderKind, pub base_url: String, #[serde(default)] pub api_key: Option<String> }
    pub struct AccountModelCatalog { pub models: Vec<String> }
    #[derive(PartialEq)] pub struct CodexModel { pub model: String, pub display_name: String, #[serde(default)] pub description: String, #[serde(default)] pub is_default: bool }
    #[derive(Default)] pub(crate) struct CodexBridgeStatus { pub paired: bool, pub online: bool, pub model: Option<String>, pub models: Vec<CodexModel>, #[serde(default)] pub mode: Option<BridgeMode>, #[serde(default)] pub account_label: Option<String>, #[serde(default)] pub auth_required: bool }
    pub struct ModelConfigInput { pub provider: ModelProviderKind, pub base_url: String, pub model: String, pub api_key: Option<String>, #[serde(default)] pub source: ModelConfigSource }
    pub struct ModelConnectionTest { pub ok: bool, pub model: String, pub latency_ms: u128 }
    #[derive(PartialEq, Eq)] pub struct AntigravityModel { pub model: String, pub display_name: String, #[serde(default)] pub is_default: bool }
    #[derive(Default, PartialEq, Eq)] pub struct AntigravityStatus { pub available: bool, #[serde(default)] pub default_model: Option<String>, #[serde(default)] pub models: Vec<AntigravityModel>, #[serde(default)] pub error: Option<String> }
}
st! { pub(crate) struct BridgePairing { pub id: String, pub code: String } }
