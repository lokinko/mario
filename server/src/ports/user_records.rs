//! User record capabilities for independent business entry points.
use super::user_account::{PortfolioAccount, WatchAccount};
use crate::models::{daily as dm, methodology as me, options::OptionPriceInput, portfolio as pm};
use crate::models::{research as rm, watch as wm};
use crate::AppResult as R;
type S = pm::Snapshot;
type Ev = rm::ResearchEvidence;
pub(crate) trait LedgerAccount: PortfolioAccount {
    fn save_profile(&self, p: &pm::FinancialProfile) -> R<S>;
    fn delete_holding(&self, id: &str, i: &pm::HoldingDeleteInput) -> R<S>;
    fn save_holding_trade(&self, i: &pm::HoldingTradeInput) -> R<S>;
    fn update_holding_trade(&self, id: &str, i: &pm::HoldingTradeUpdateInput) -> R<S>;
    fn delete_holding_trade(&self, id: &str, i: &pm::HoldingTradeDeleteInput) -> R<S>;
    fn update_holding_amount(&self, id: &str, i: &dm::AmountInput) -> R<S>;
    fn update_option_price(&self, id: &str, i: &OptionPriceInput) -> R<S>;
    fn daily_compare(&self, q: &dm::CompareQuery) -> R<dm::DailyComparison>;
    fn financial_history(&self, id: &str) -> R<serde_json::Value>;
    fn preview_trade_repair(
        &self,
        id: &str,
        i: &pm::TradeRepairInput,
    ) -> R<pm::HoldingTradeSummary>;
    fn repair_trades(&self, id: &str, i: &pm::TradeRepairInput) -> R<S>;
    fn declare_corporate_action(&self, id: &str, i: &pm::ManualCorporateActionInput) -> R<S>;
    fn review_corporate_action(
        &self,
        id: &str,
        i: &pm::ConfirmCorporateActionInput,
        m: &str,
    ) -> R<S>;
    fn replay_financial_request(&self, m: &str, p: &str, i: &serde_json::Value) -> R<Option<S>>;
}
pub(crate) trait WatchManagement: WatchAccount {
    fn watch_entries(&self) -> R<Vec<wm::WatchEntry>>;
    fn watch_rules(&self) -> R<wm::rules::WatchRules>;
    fn save_watch_rules(&self, r: wm::rules::WatchRules, e: wm::rules::WatchRules) -> R<()>;
    fn watch_row(&self, s: &str) -> R<wm::WatchRow>;
    fn save_watch(&self, i: wm::WatchInput) -> R<wm::WatchEntry>;
    fn add_watch_if_missing(&self, i: wm::WatchInput) -> R<wm::WatchEntry>;
    fn delete_watch(&self, s: &str) -> R<()>;
    fn read_watch_alerts(&self, s: &str) -> R<()>;
    fn set_watch_pinned(&self, s: &str, p: bool) -> R<wm::WatchEntry>;
    fn set_watch_grid(&self, s: &str, p: Option<wm::grid::GridPlan>) -> R<()>;
}
pub(crate) trait EvidenceAccount: Send + Sync {
    fn research_evidence(&self) -> R<Vec<Ev>>;
    fn research_evidence_summary(&self) -> R<Vec<Ev>> {
        self.research_evidence()
    }
    fn add_research_evidence(&self, i: &rm::ResearchEvidenceInput) -> R<Ev>;
    fn research_attachment(&self, id: &str, aid: &str) -> R<rm::ResearchAttachmentDownload>;
    fn set_research_evidence_status(&self, id: &str, a: bool) -> R<Ev>;
    fn set_research_evidence_tags(&self, id: &str, i: &rm::ResearchEvidenceTagsInput) -> R<Ev>;
}
pub(crate) trait MethodologyAccount: Send + Sync {
    fn investment_methodology(&self) -> R<me::InvestmentMethodology>;
    fn save_investment_methodology(
        &self,
        i: me::InvestmentMethodologyInput,
    ) -> R<me::InvestmentMethodology>;
}
