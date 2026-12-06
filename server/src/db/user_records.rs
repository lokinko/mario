//! Persistence adapters for owned record capabilities; transactions remain in their repositories.
use crate::models::daily::{AmountInput, CompareQuery, DailyComparison};
use crate::models::methodology::{InvestmentMethodology, InvestmentMethodologyInput};
use crate::models::options::OptionPriceInput;
use crate::models::portfolio::{ConfirmCorporateActionInput, FinancialProfile};
use crate::models::portfolio::{HoldingDeleteInput, HoldingTradeDeleteInput, HoldingTradeInput};
use crate::models::portfolio::{HoldingTradeSummary, HoldingTradeUpdateInput};
use crate::models::portfolio::{ManualCorporateActionInput, Snapshot, TradeRepairInput};
use crate::models::research::{ResearchAttachmentDownload, ResearchEvidence};
use crate::models::research::{ResearchEvidenceInput, ResearchEvidenceTagsInput};
use crate::models::watch::{grid::GridPlan, rules::WatchRules, WatchEntry, WatchInput, WatchRow};
use crate::ports::user_records::WatchManagement;
use crate::ports::user_records::{EvidenceAccount, LedgerAccount, MethodologyAccount};
use crate::{db::Database, AppResult};
impl LedgerAccount for Database {
    fwd! { Database;
        fn save_profile(&self, p: &FinancialProfile) -> AppResult<Snapshot>;
        fn delete_holding(&self, id: &str, i: &HoldingDeleteInput) -> AppResult<Snapshot>;
        fn save_holding_trade(&self, i: &HoldingTradeInput) -> AppResult<Snapshot>;
        fn update_holding_trade(&self, id: &str, i: &HoldingTradeUpdateInput) -> AppResult<Snapshot>;
        fn delete_holding_trade(&self, id: &str, i: &HoldingTradeDeleteInput) -> AppResult<Snapshot>;
        fn update_holding_amount(&self, id: &str, i: &AmountInput) -> AppResult<Snapshot>;
        fn update_option_price(&self, id: &str, i: &OptionPriceInput) -> AppResult<Snapshot>;
        fn daily_compare(&self, q: &CompareQuery) -> AppResult<DailyComparison>;
        fn financial_history(&self, id: &str) -> AppResult<serde_json::Value>;
        fn preview_trade_repair(&self, id: &str, i: &TradeRepairInput) -> AppResult<HoldingTradeSummary>;
        fn repair_trades(&self, id: &str, i: &TradeRepairInput) -> AppResult<Snapshot>;
        fn declare_corporate_action(&self, id: &str, i: &ManualCorporateActionInput) -> AppResult<Snapshot>;
        fn review_corporate_action(&self, id: &str, i: &ConfirmCorporateActionInput, m: &str) -> AppResult<Snapshot>;
        fn replay_financial_request(&self, m: &str, p: &str, i: &serde_json::Value) -> AppResult<Option<Snapshot>>;
    }
}
impl WatchManagement for Database {
    fwd! { Database;
        fn watch_entries(&self) -> AppResult<Vec<WatchEntry>>;
        fn watch_rules(&self) -> AppResult<WatchRules>;
        fn save_watch_rules(&self, r: WatchRules, e: WatchRules) -> AppResult<()>;
        fn watch_row(&self, s: &str) -> AppResult<WatchRow>;
        fn save_watch(&self, i: WatchInput) -> AppResult<WatchEntry>;
        fn add_watch_if_missing(&self, i: WatchInput) -> AppResult<WatchEntry>;
        fn delete_watch(&self, s: &str) -> AppResult<()>;
        fn read_watch_alerts(&self, s: &str) -> AppResult<()>;
        fn set_watch_pinned(&self, s: &str, p: bool) -> AppResult<WatchEntry>;
        fn set_watch_grid(&self, s: &str, p: Option<GridPlan>) -> AppResult<()>;
    }
}
impl EvidenceAccount for Database {
    fwd! { Database;
        fn research_evidence(&self) -> AppResult<Vec<ResearchEvidence>>;
        fn research_evidence_summary(&self) -> AppResult<Vec<ResearchEvidence>>;
        fn add_research_evidence(&self, i: &ResearchEvidenceInput) -> AppResult<ResearchEvidence>;
        fn research_attachment(&self, id: &str, aid: &str) -> AppResult<ResearchAttachmentDownload>;
        fn set_research_evidence_status(&self, id: &str, active: bool) -> AppResult<ResearchEvidence>;
        fn set_research_evidence_tags(&self, id: &str, i: &ResearchEvidenceTagsInput) -> AppResult<ResearchEvidence>;
    }
}
impl MethodologyAccount for Database {
    fwd! { Database;
        fn investment_methodology(&self) -> AppResult<InvestmentMethodology>;
        fn save_investment_methodology(&self, i: InvestmentMethodologyInput) -> AppResult<InvestmentMethodology>;
    }
}
