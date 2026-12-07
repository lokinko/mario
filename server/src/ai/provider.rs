use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::error::AppResult;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ModelUsage {
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct ModelCompletion {
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

impl ChatMessage {
    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: "system".into(),
            content: content.into(),
        }
    }
    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: "user".into(),
            content: content.into(),
        }
    }
}

pub(crate) type DeltaCallback = Box<dyn Fn(&str) + Send + Sync>;

#[async_trait]
pub trait ModelProvider: Send + Sync {
    async fn search(&self, _messages: Vec<ChatMessage>) -> AppResult<SearchCompletion> {
        Err(crate::error::AppError::Model(
            "当前模型未实现原生网页搜索".into(),
        ))
    }
    async fn complete(&self, messages: Vec<ChatMessage>) -> AppResult<ModelCompletion>;
    fn model_name(&self) -> &str;
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchSource {
    pub url: String,
    pub title: String,
    pub claim: String,
    pub original: bool,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SearchCompletion {
    pub api_calls: usize,
    pub content: String,
    pub usage: ModelUsage,
    pub sources: Vec<SearchSource>,
    pub search_calls: usize,
    pub warnings: Vec<String>,
}
