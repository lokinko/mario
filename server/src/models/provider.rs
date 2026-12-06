use serde::{Deserialize, Serialize};

use crate::{AppError, AppResult};

/// Frozen execution destination. Credentials deliberately have no Debug or serialization.
#[derive(Clone)]
pub(crate) struct ModelTarget {
    pub config: crate::models::connection::ModelConfig,
    pub credential: String,
}

/// Fixed local endpoint identifier for the native Antigravity CLI channel.
pub const ANTIGRAVITY_BASE_URL: &str = "antigravity://local";

/// Model endpoint family. The kebab-case form is the stored setting value and wire format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ModelProviderKind {
    OpenaiResponses,
    OpenaiChat,
    Anthropic,
    /// Local ChatGPT OAuth model reached through the paired bridge.
    CodexBridge,
    /// Native Antigravity model reached through the local `agy` CLI.
    Antigravity,
}

impl ModelProviderKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::OpenaiResponses => "openai-responses",
            Self::OpenaiChat => "openai-chat",
            Self::Anthropic => "anthropic",
            Self::CodexBridge => "codex-bridge",
            Self::Antigravity => "antigravity",
        }
    }

    /// Native providers call a remote HTTP model API with a stored API key.
    pub const fn is_native(self) -> bool {
        matches!(
            self,
            Self::OpenaiResponses | Self::OpenaiChat | Self::Anthropic
        )
    }
}

impl std::fmt::Display for ModelProviderKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for ModelProviderKind {
    type Err = AppError;

    fn from_str(value: &str) -> AppResult<Self> {
        Ok(match value {
            "openai-responses" => Self::OpenaiResponses,
            "openai-chat" => Self::OpenaiChat,
            "anthropic" => Self::Anthropic,
            "codex-bridge" => Self::CodexBridge,
            "antigravity" => Self::Antigravity,
            _ => {
                return Err(AppError::Validation(
                    "请选择 OpenAI Chat Completions、OpenAI Responses、Anthropic Messages、本机 ChatGPT 桥接或 Antigravity 原生模型"
                        .into(),
                ))
            }
        })
    }
}

/// The destination a stored model credential may be sent to.
pub(crate) fn model_key_binding(provider: ModelProviderKind, base_url: &str) -> String {
    format!("{} {}", provider, base_url.trim_end_matches('/'))
}

#[cfg(test)]
mod tests {
    use crate::models::provider::ModelProviderKind;

    #[test]
    fn stored_and_wire_names_round_trip() {
        for kind in [
            ModelProviderKind::OpenaiResponses,
            ModelProviderKind::OpenaiChat,
            ModelProviderKind::Anthropic,
            ModelProviderKind::CodexBridge,
            ModelProviderKind::Antigravity,
        ] {
            assert_eq!(kind.as_str().parse::<ModelProviderKind>().unwrap(), kind);
            assert_eq!(
                serde_json::to_value(kind).unwrap(),
                serde_json::json!(kind.as_str())
            );
        }
        assert!(!ModelProviderKind::Antigravity.is_native());
        assert!("openai-compatible".parse::<ModelProviderKind>().is_err());
        assert!("codex".parse::<ModelProviderKind>().is_err());
    }
}
