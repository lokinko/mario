//! Modular investment analysis workflow contracts (v1).
use crate::models::analysis::{AnalysisClaim, OutputValidationTrace};
pub const RESEARCH_FINDINGS_MAX: usize = 10;
pub const RESEARCH_NOTES_MAX: usize = 6;
pub const RESEARCH_NOTE_CHARS: usize = 300;
pub const MODULE_STANCE_CHARS: usize = 120;
pub const MODULE_SUMMARY_CHARS: usize = 600;
pub const MODULE_ITEM_CHARS: usize = 240;
pub const MODULE_GAP_CHARS: usize = 180;
pub const MODULE_FACTS_MAX: usize = 5;
se! {
    #[derive(Default)] pub enum ExecutionMode { #[default] Council, Fast }
    pub enum ResearchCheckStatus { Covered, NotApplicable, MissingSource }
}
dto! {
    #[derive(PartialEq, Eq)] pub struct RouteTrace { pub domain: String, pub domain_label: String, pub execution_mode: ExecutionMode, pub reason: String, #[serde(default, skip_serializing_if = "Vec::is_empty")] pub companies: Vec<String> }
    #[derive(PartialEq, Eq)] #[serde(deny_unknown_fields)] pub struct ResearchCheck { pub index: usize, pub status: ResearchCheckStatus, pub note: String }
    #[derive(PartialEq)] #[serde(deny_unknown_fields)] pub struct ResearchBrief { pub findings: Vec<AnalysisClaim>, pub counterpoints: Vec<String>, pub unknowns: Vec<String>, pub checks: Vec<ResearchCheck> }
    pub struct ResearchTrace { #[serde(default)] pub brief: Option<ResearchBrief>, #[serde(default)] pub validation: Option<OutputValidationTrace>, #[serde(default)] pub failure: Option<String> }
    #[derive(PartialEq)] #[serde(deny_unknown_fields)] pub struct ModuleAnalysis { pub stance: String, pub summary: String, pub key_points: Vec<String>, pub triggers: Vec<String>, #[serde(default)] pub data_gaps: Vec<String>, #[serde(default)] pub facts: Vec<AnalysisClaim> }
    pub struct ModuleTrace { pub id: String, pub module: String, pub label: String, #[serde(default)] pub analysis: Option<ModuleAnalysis>, #[serde(default)] pub validation: Option<OutputValidationTrace>, #[serde(default)] pub failure: Option<String> }
    pub struct SynthesisTrace { pub status: String, pub modules_used: usize, pub modules_total: usize, #[serde(default)] pub validation: Option<OutputValidationTrace> }
}
