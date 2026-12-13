//! Account capabilities used by AI use cases. No SQL, arbitrary settings or user writes.
use super::account::AccountSession;
use crate::models::connection::ModelConfig;
use crate::models::daily_review as dr;
use crate::models::provider::ModelProviderKind;
use crate::AppResult as R;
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
