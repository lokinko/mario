pub(crate) mod antigravity;
pub(crate) mod bridge;
pub(crate) mod chatgpt;
mod council;
mod daily_review;
mod dreaming;
pub(crate) mod management;
pub(crate) mod model_catalog;
mod native_provider;
mod orchestrator;
mod provider;
#[cfg(test)]
mod qa_eval;
pub(crate) mod streaming;
mod structured_output;
mod workflow;
pub use daily_review::generate_daily_review;
pub use dreaming::dream;
pub use native_provider::NativeModelProvider;
pub use orchestrator::InvestmentOrchestrator;
#[cfg(test)]
pub use provider::ModelCompletion;
pub use provider::{ChatMessage, ModelProvider};
