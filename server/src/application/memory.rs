//! Memory use cases: overview, user edits and dreaming with a frozen input.
use super::analysis::frozen_credentials;
use super::model_settings::{configuration, ServerOpenAi};
use crate::models::memory::DREAM_DUE_AFTER;
use crate::models::memory::{screen_operations, DreamInput, MemoryNote, MemoryOverview};
use crate::AppResult;
use crate::{ports::ai_account::MemoryAccount, ports::analysis::AnalysisExecutor, AppError};
pub(crate) struct MemoryService<'a, A: MemoryAccount> {
    db: &'a A,
    server: Option<&'a ServerOpenAi>,
}
impl<'a, A: MemoryAccount> MemoryService<'a, A> {
    pub fn new(db: &'a A, server: Option<&'a ServerOpenAi>) -> Self {
        Self { db, server }
    }
    pub fn overview(&self) -> AppResult<MemoryOverview> {
        let enabled = self
            .db
            .analysis_settings()?
            .context_selection
            .include_memory;
        let (_, pending_analyses) = self.db.undreamed_analyses()?;
        Ok(MemoryOverview {
            items: self.db.memory_notes()?,
            dream: self.db.dream_state()?,
            pending_analyses,
            dream_due: enabled && pending_analyses >= DREAM_DUE_AFTER,
            enabled,
        })
    }
    pub fn set_status(&self, id: &str, active: bool) -> AppResult<MemoryNote> {
        self.db.set_memory_status(id, active)
    }
    pub fn delete(&self, id: &str) -> AppResult<()> {
        self.db.delete_memory(id)
    }
    /// Runs with the caller's account lock held; the lock is released only while the model runs.
    pub async fn dream(&self, executor: &dyn AnalysisExecutor) -> AppResult<MemoryOverview> {
        reject!(
            !self
                .db
                .analysis_settings()?
                .context_selection
                .include_memory,
            "分析默认设置已关闭长期记忆，不会整理新的记忆"
        );
        let (analyses, _) = self.db.undreamed_analyses()?;
        reject!(analyses.is_empty(), "暂无新的分析需要整理");
        let input = DreamInput {
            analyses,
            memories: self.db.active_memory_notes()?,
        };
        let watermark = self.db.dream_state()?.dreamed_through;
        let config = configuration(self.db, self.server)?;
        let api_key = frozen_credentials(self.db, self.server, &config)?;
        let outcome = self
            .db
            .without_account_lock(tokio::time::timeout(
                crate::models::inference::DREAM_TIMEOUT,
                executor.dream(config, api_key, input.clone()),
            ))
            .await?
            .unwrap_or_else(|_| {
                Err(AppError::Model(
                    crate::models::inference::DREAM_TIMEOUT_MESSAGE.into(),
                ))
            })?;
        let current = DreamInput {
            analyses: input.analyses.clone(),
            memories: self.db.active_memory_notes()?,
        };
        reject!(
            current.revision() != input.revision()
                || self.db.dream_state()?.dreamed_through != watermark,
            Conflict,
            "整理期间记忆已被修改或已有其他整理完成，请刷新后重试"
        );
        let (accepted, rejected) = screen_operations(&input, &outcome.proposal);
        self.db.apply_dream(&input, &accepted, rejected)?;
        self.overview()
    }
}
