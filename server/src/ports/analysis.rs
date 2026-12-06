//! Execution port consumes frozen data and has no storage or HTTP dependency.
use crate::{
    models::{
        connection::ModelConfig,
        daily_review::{AiReviewOutcome, DailyReviewPromptInput},
    },
    AppError, AppResult,
};
use async_trait::async_trait;

#[async_trait]
pub(crate) trait AnalysisExecutor: Send + Sync {
    /// Generate microblog-style daily review insights from frozen portfolio & official filings.
    async fn daily_review(
        &self,
        _config: ModelConfig,
        _api_key: Option<String>,
        _input: DailyReviewPromptInput,
    ) -> AppResult<AiReviewOutcome> {
        Err(AppError::Validation("当前执行器不支持每日自动复盘".into()))
    }
}
