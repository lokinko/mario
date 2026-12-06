//! Request assembly and sealed, purpose-specific handler capabilities.
use crate::application::announcements::PublicAnnouncementService;
use crate::application::dividend_calendar::DividendCalendarService;
use crate::application::dividend_plans::PublicDividendPlanService;
use crate::application::model_settings::{ModelServices, ServerOpenAi};
use crate::application::portfolio::{MarketServices, PortfolioService};
use crate::application::watch_catalog::WatchCatalogService;
use crate::ports::ai_account::ModelSettingsStore;
use crate::ports::ai_account::{AnalysisAccount, DailyReviewAccount, MemoryAccount};
use crate::ports::ai_records::{AnalysisArchive, AnalysisPresets};
use crate::ports::user_records::{EvidenceAccount, LedgerAccount, MethodologyAccount};
use crate::ports::{analysis::AnalysisExecutor, market::SecurityMarketProvider};
use crate::{db::Database, AppResult};
use crate::{ports::user_account::PortfolioAccount, ports::user_records::WatchManagement};
use axum::{extract::FromRequestParts, Extension};
use std::sync::Arc;
st! {
    pub(crate) struct RequestContextParts { pub model_services: Arc<ModelServices>, pub db: Database, pub user_id: String, pub is_superuser: bool, pub watch_provider: Arc<dyn SecurityMarketProvider>, pub watch_catalog: Arc<WatchCatalogService>, pub dividend_calendar: Arc<DividendCalendarService>, pub dividend_plans: Arc<PublicDividendPlanService>, pub announcements: Arc<PublicAnnouncementService>, pub market: Arc<MarketServices>, pub analysis_executor: Arc<dyn AnalysisExecutor> }
    pub(crate) struct RequestContext { parts: RequestContextParts }
}
impl From<RequestContextParts> for RequestContext {
    fn from(parts: RequestContextParts) -> Self {
        Self { parts }
    }
}
impl RequestContext {
    pub fn lock_account(&self) -> AppResult<impl Send + '_> {
        self.parts.db.lock_account()
    }
    pub fn revision(&self) -> AppResult<String> {
        self.parts.db.revision()
    }
    pub fn is_dirty(&self) -> bool {
        self.parts.db.is_dirty()
    }
    pub fn replay_financial_request(
        &self,
        method: &str,
        path: &str,
        input: &serde_json::Value,
    ) -> AppResult<Option<crate::models::portfolio::Snapshot>> {
        self.parts.db.replay_financial_request(method, path, input)
    }
}
macro_rules! scoped_context {
    ($($name:ident { $($m:item)* })*) => {
        $(
            pub(crate) struct $name(Arc<RequestContext>);
            impl<S: Send + Sync> FromRequestParts<S> for $name {
                type Rejection = axum::extract::rejection::ExtensionRejection;
                async fn from_request_parts(parts: &mut axum::http::request::Parts, state: &S) -> Result<Self, Self::Rejection> {
                    Ok(Self(Extension::<Arc<RequestContext>>::from_request_parts(parts, state).await?.0))
                }
            }
            impl $name { $($m)* }
        )*
    };
}
scoped_context! {
    PortfolioContext {
        pub fn account(&self) -> &impl LedgerAccount { &self.0.parts.db }
        pub fn portfolio(&self) -> PortfolioService<'_, impl PortfolioAccount> { self.0.parts.market.for_account(&self.0.parts.db) }
        pub fn provider(&self) -> Arc<dyn SecurityMarketProvider> { self.0.parts.watch_provider.clone() }
        pub fn catalog(&self) -> &WatchCatalogService { &self.0.parts.watch_catalog }
    }
    WatchContext {
        pub fn account(&self) -> &impl WatchManagement { &self.0.parts.db }
        pub fn provider(&self) -> Arc<dyn SecurityMarketProvider> { self.0.parts.watch_provider.clone() }
        pub fn catalog(&self) -> &Arc<WatchCatalogService> { &self.0.parts.watch_catalog }
        pub fn calendar(&self) -> &DividendCalendarService { &self.0.parts.dividend_calendar }
        pub fn user_id(&self) -> &str { &self.0.parts.user_id }
        pub fn is_superuser(&self) -> bool { self.0.parts.is_superuser }
    }
    EvidenceContext { pub fn account(&self) -> &impl EvidenceAccount { &self.0.parts.db } }
    MethodologyContext { pub fn account(&self) -> &impl MethodologyAccount { &self.0.parts.db } }
    AnalysisContext {
        pub fn account(&self) -> &impl AnalysisAccount { &self.0.parts.db }
        pub fn archive(&self) -> &impl AnalysisArchive { &self.0.parts.db }
        pub fn server(&self) -> Option<&ServerOpenAi> { self.0.parts.model_services.server.as_ref() }
        pub fn executor(&self) -> &dyn AnalysisExecutor { self.0.parts.analysis_executor.as_ref() }
    }
    MemoryContext {
        pub fn account(&self) -> &impl MemoryAccount { &self.0.parts.db }
        pub fn server(&self) -> Option<&ServerOpenAi> { self.0.parts.model_services.server.as_ref() }
        pub fn executor(&self) -> &dyn AnalysisExecutor { self.0.parts.analysis_executor.as_ref() }
    }
    DailyReviewContext {
        pub fn account(&self) -> &impl DailyReviewAccount { &self.0.parts.db }
        pub fn server(&self) -> Option<&ServerOpenAi> { self.0.parts.model_services.server.as_ref() }
        pub fn executor(&self) -> &dyn AnalysisExecutor { self.0.parts.analysis_executor.as_ref() }
        pub fn announcements(&self) -> &Arc<PublicAnnouncementService> { &self.0.parts.announcements }
        pub fn dividend_plans(&self) -> &Arc<PublicDividendPlanService> { &self.0.parts.dividend_plans }
    }
    ModelSettingsContext {
        pub fn account(&self) -> &impl ModelSettingsStore { &self.0.parts.db }
        pub fn presets(&self) -> &impl AnalysisPresets { &self.0.parts.db }
        pub fn services(&self) -> &ModelServices { &self.0.parts.model_services }
    }
    BridgeContext {
        pub fn account(&self) -> &impl ModelSettingsStore { &self.0.parts.db }
        pub fn services(&self) -> &ModelServices { &self.0.parts.model_services }
    }
    BackupContext {
        pub fn revision(&self) -> AppResult<String> { self.0.revision() }
        pub fn export(&self) -> AppResult<crate::db::SyncDataset> { self.0.parts.db.export_sync_data() }
        pub fn is_empty_for_import(&self) -> AppResult<bool> { self.0.parts.db.is_empty_for_import() }
        pub fn import(&self, data: &serde_json::Value) -> AppResult<()> { self.0.parts.db.import_account_data(data) }
    }
}
