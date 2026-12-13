//! AI-owned contracts for scheduled daily portfolio review and microblog-style feed items.
use crate::{AppError, AppResult};
pub(crate) const DAILY_REVIEW_DEFAULT_TIME: &str = "07:30";
pub(crate) const DAILY_REVIEW_MAX_AI_POSTS: usize = 8;
ce! {
    #[derive(Default)] pub enum DailyReviewScope { #[default] HoldingsAndWatch, HoldingsOnly }
    pub enum DailyReviewTrigger { Scheduled, Manual }
    pub enum DailyReviewRunStatus { Completed, Degraded, Failed }
    pub enum DailyReviewAiStatus { Completed, SkippedNoModel, Failed, Empty }
    pub enum DailyReviewItemKind { PortfolioSummary, HoldingMove, OfficialAnnouncement, DividendUpdate, WatchSignal, AiInsight, ExternalClue }
    pub enum DailyReviewItemOrigin { DeterministicFact, OfficialFiling, AiReview, WebClue }
    pub enum DailyReviewImportance { High, Medium, Normal }
    #[derive(Default)] pub enum MetricTone { Positive, Negative, #[default] Neutral }
}
impl DailyReviewItemKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PortfolioSummary => "portfolioSummary",
            Self::HoldingMove => "holdingMove",
            Self::OfficialAnnouncement => "officialAnnouncement",
            Self::DividendUpdate => "dividendUpdate",
            Self::WatchSignal => "watchSignal",
            Self::AiInsight => "aiInsight",
            Self::ExternalClue => "externalClue",
        }
    }
}
impl DailyReviewImportance {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::High => "high",
            Self::Medium => "medium",
            Self::Normal => "normal",
        }
    }
}
fn default_true() -> bool {
    true
}
fn default_schedule_time() -> String {
    DAILY_REVIEW_DEFAULT_TIME.into()
}
dto! {
    #[derive(PartialEq, Eq)] pub struct DailyReviewSettings { #[serde(default = "default_true")] pub enabled: bool, #[serde(default = "default_schedule_time")] pub schedule_time: String, #[serde(default)] pub scope: DailyReviewScope, #[serde(default = "default_true")] pub web_search: bool }
    #[derive(PartialEq, Eq, Default)] #[serde(default)]
    pub struct DailyReviewMetric { pub label: String, pub value: String, pub tone: MetricTone, pub sensitive: bool, }
    #[derive(PartialEq, Eq, Default)] #[serde(default)]
    pub struct DailyReviewSource { pub label: String, pub url: String, pub publisher: String, pub published_on: String, }
    #[derive(PartialEq, Eq)] pub struct DailyReviewFeedItem { pub id: String, pub run_id: String, pub review_day: String, pub kind: DailyReviewItemKind, pub origin: DailyReviewItemOrigin, pub importance: DailyReviewImportance, pub title: String, pub summary: String, pub body: String, #[serde(default)] pub symbol: Option<String>, #[serde(default)] pub asset_name: Option<String>, #[serde(default)] pub metrics: Vec<DailyReviewMetric>, #[serde(default)] pub sources: Vec<DailyReviewSource>, #[serde(default)] pub tags: Vec<String>, #[serde(default)] pub read_at: Option<String>, pub created_at: String }
    #[derive(PartialEq, Eq)] pub struct DailyReviewRun { pub id: String, pub review_day: String, pub trigger: DailyReviewTrigger, pub status: DailyReviewRunStatus, pub ai_status: DailyReviewAiStatus, #[serde(default)] pub ai_model: Option<String>, #[serde(default)] pub degraded_reason: Option<String>, pub item_count: usize, pub announcement_count: usize, pub created_at: String }
    #[derive(Default)] #[serde(default)]
    pub struct DailyReviewFeedQuery { pub day: Option<String>, pub kind: Option<String>, pub symbol: Option<String>, pub unread_only: Option<bool>, pub before: Option<String>, pub limit: Option<usize>, }
    pub struct DailyReviewFeedResponse { pub settings: DailyReviewSettings, pub timezone: String, pub latest_review_day: Option<String>, pub unread_count: usize, pub runs: Vec<DailyReviewRun>, pub items: Vec<DailyReviewFeedItem>, pub has_more: bool, pub next_before: Option<String>, }
    #[derive(Default)] #[serde(default)]
    pub struct DailyReviewRunInput { pub review_day: Option<String>, }
    pub struct DailyReviewRunResult { pub run: DailyReviewRun, pub feed: DailyReviewFeedResponse, }
    #[derive(Default)] #[serde(default)]
    pub struct DailyReviewReadInput { pub id: Option<String>, pub all: Option<bool>, }
    pub struct DailyReviewReadResult { pub ok: bool, pub unread_count: usize, }
    #[derive(Default)] #[serde(default)] pub struct ReviewTrackedAsset { pub symbol: String, pub name: String, pub asset_class: String, pub in_portfolio: bool, pub in_watchlist: bool, pub currency: String, pub market_value: Option<f64>, pub weight_pct: Option<f64>, pub unrealized_pnl_pct: Option<f64>, pub day_change_amount: Option<f64>, pub day_change_pct: Option<f64>, pub pct_point_change: Option<f64>, pub change_kind: String, pub valuation_date: String }
    pub struct ReviewWatchSignal { pub symbol: String, pub name: String, pub day: String, pub alert: bool, pub summary: String, }
    pub struct DailyReviewPortfolioSummary { pub review_day: String, pub base_currency: String, pub total_assets: Option<f64>, pub net_assets: Option<f64>, pub previous_day_change: Option<f64>, pub previous_day_change_pct: Option<f64>, pub carried: bool, pub missing_fx: Vec<String>, }
    pub struct DailyReviewUserContext { pub timezone: String, pub today: String, pub review_day: String, pub portfolio: Option<DailyReviewPortfolioSummary>, pub tracked_assets: Vec<ReviewTrackedAsset>, pub watch_signals: Vec<ReviewWatchSignal>, }
    pub struct ReviewAnnouncementBrief { pub symbol: String, pub stock_name: String, pub title: String, pub category: String, pub published_on: String, pub source_name: String, pub source_url: String, pub importance: String, }
    pub struct ReviewDividendPlanBrief { pub symbol: String, pub stock_name: String, pub report_period: String, pub stage: String, pub cash_per_10: Option<String>, pub ex_dividend_date: Option<String>, pub announced_on: String, }
    pub struct DailyReviewPromptInput { pub review_day: String, pub web_search: bool, pub portfolio: Option<DailyReviewPortfolioSummary>, pub assets: Vec<ReviewTrackedAsset>, pub announcements: Vec<ReviewAnnouncementBrief>, pub dividend_plans: Vec<ReviewDividendPlanBrief>, pub watch_signals: Vec<ReviewWatchSignal>, }
    pub struct AiReviewPostDraft { pub kind: DailyReviewItemKind, pub importance: DailyReviewImportance, pub title: String, pub summary: String, pub body: String, #[serde(default)] pub symbol: Option<String>, #[serde(default)] pub asset_name: Option<String>, #[serde(default)] pub tags: Vec<String>, #[serde(default)] pub sources: Vec<DailyReviewSource> }
    pub struct AiReviewOutcome { pub posts: Vec<AiReviewPostDraft>, pub model_name: String, pub warnings: Vec<String>, pub web_sources_used: usize, }
}
impl Default for DailyReviewSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            schedule_time: DAILY_REVIEW_DEFAULT_TIME.into(),
            scope: DailyReviewScope::HoldingsAndWatch,
            web_search: true,
        }
    }
}
impl DailyReviewSettings {
    pub fn validate(&self) -> AppResult<()> {
        parse_hhmm(&self.schedule_time).map(|_| ())
    }
}
pub(crate) fn parse_hhmm(value: &str) -> AppResult<(u32, u32)> {
    let (h, m) = value
        .trim()
        .split_once(':')
        .filter(|(h, m)| h.len() == 2 && m.len() == 2)
        .ok_or_else(|| AppError::Validation("触发时间格式必须为 HH:MM（例如 07:30）".into()))?;
    let hour: u32 = h
        .parse()
        .map_err(|_| AppError::Validation("触发时间小时无效".into()))?;
    let minute: u32 = m
        .parse()
        .map_err(|_| AppError::Validation("触发时间分钟无效".into()))?;
    reject!(hour > 23 || minute > 59, "触发时间超出 00:00–23:59 范围");
    Ok((hour, minute))
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_schedule_time_format() {
        assert_eq!(parse_hhmm("07:30").unwrap(), (7, 30));
        assert_eq!(parse_hhmm("00:00").unwrap(), (0, 0));
        assert_eq!(parse_hhmm("23:59").unwrap(), (23, 59));
        assert!(parse_hhmm("7:30").is_err());
        assert!(parse_hhmm("24:00").is_err());
        assert!(parse_hhmm("12:60").is_err());
        assert!(parse_hhmm("bad").is_err());
    }
}
