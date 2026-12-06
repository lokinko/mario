//! Account capabilities used by AI use cases. No SQL, arbitrary settings or user writes.
use super::account::AccountSession;
use crate::models::accounting::analysis::AuthorizedFinancialContext;
use crate::models::connection::ModelConfig;
use crate::models::methodology::InvestmentMethodology;
use crate::models::provider::ModelProviderKind;
use crate::models::{analysis as am, daily_review as dr, memory as mm, research, watch};
use crate::AppResult as R;
type Ev = research::ResearchEvidence;
pub(crate) trait ModelConfiguration: Send + Sync {
    fn model_config(&self) -> R<ModelConfig>;
    fn model_source(&self) -> R<Option<String>>;
    fn selected_server_model(&self) -> R<Option<String>>;
    fn model_key_binding(&self) -> R<Option<String>>;
    fn model_credential(&self) -> R<String>;
    fn bridge_id(&self) -> R<Option<String>>;
}
pub(crate) trait ModelSettingsStore: ModelConfiguration + AccountSession {
    fn revision(&self) -> R<String>;
    fn save_model_configuration(
        &self,
        p: ModelProviderKind,
        u: &str,
        m: &str,
        k: Option<&str>,
    ) -> R<()>;
    fn save_server_model(&self, m: &str) -> R<()>;
    fn set_bridge_id(&self, id: &str) -> R<()>;
    fn clear_bridge_id(&self) -> R<()>;
    fn remove_model_credential(&self) -> R<()>;
}
pub(crate) trait UserAnalysisSources: Send + Sync {
    fn investment_methodology(&self) -> R<InvestmentMethodology>;
    fn financial_context(&self, s: &am::ContextSelection) -> R<AuthorizedFinancialContext>;
    fn research_evidence(&self) -> R<Vec<Ev>>;
    fn watch_board(&self, d: chrono::NaiveDate) -> R<watch::WatchBoard>;
}
pub(crate) trait AnalysisAccount:
    ModelConfiguration + AccountSession + UserAnalysisSources
{
    fn active_memory_notes(&self) -> R<Vec<mm::MemoryNote>>;
    fn automatic_research_evidence(&self) -> R<Vec<Ev>>;
    fn save_analysis(&self, r: &am::AnalysisResult, q: &str) -> R<()>;
}
pub(crate) trait MemoryAccount: ModelConfiguration + AccountSession {
    fn analysis_settings(&self) -> R<am::AnalysisSettings>;
    fn undreamed_analyses(&self) -> R<(Vec<mm::DreamSourceAnalysis>, usize)>;
    fn memory_notes(&self) -> R<Vec<mm::MemoryNote>>;
    fn active_memory_notes(&self) -> R<Vec<mm::MemoryNote>>;
    fn dream_state(&self) -> R<mm::DreamState>;
    fn set_memory_status(&self, id: &str, a: bool) -> R<mm::MemoryNote>;
    fn delete_memory(&self, id: &str) -> R<()>;
    fn apply_dream(
        &self,
        i: &mm::DreamInput,
        ops: &[mm::AcceptedOperation],
        rej: Vec<String>,
    ) -> R<mm::DreamSummary>;
}
pub(crate) trait DailyReviewAccount: ModelConfiguration + AccountSession {
    fn daily_review_settings(&self) -> R<dr::DailyReviewSettings>;
    fn save_daily_review_settings(&self, s: &dr::DailyReviewSettings)
        -> R<dr::DailyReviewSettings>;
    fn daily_review_timezone(&self) -> R<String>;
    fn daily_review_runs(&self, limit: usize) -> R<Vec<dr::DailyReviewRun>>;
    fn has_daily_review_for_day(&self, d: &str) -> R<bool>;
    fn daily_review_unread_count(&self) -> R<usize>;
    fn daily_review_items(
        &self,
        q: &dr::DailyReviewFeedQuery,
    ) -> R<(Vec<dr::DailyReviewFeedItem>, bool, Option<String>)>;
    fn save_daily_review_run(
        &self,
        r: &dr::DailyReviewRun,
        items: &[dr::DailyReviewFeedItem],
    ) -> R<()>;
    fn mark_daily_review_read(&self, id: Option<&str>, all: bool) -> R<usize>;
    fn daily_review_context(
        &self,
        d: Option<chrono::NaiveDate>,
        s: dr::DailyReviewScope,
    ) -> R<dr::DailyReviewUserContext>;
}
