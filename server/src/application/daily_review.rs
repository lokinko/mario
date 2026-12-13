//! Daily automated review use case: aggregates prior-day portfolio moves, statutory
//! CNINFO announcements, dividend plans, watch signals and AI microblog-style insights.
use super::model_settings::{configuration, frozen_credentials, ServerOpenAi};
use crate::models::daily_review::ReviewTrackedAsset;
use crate::models::daily_review::{parse_hhmm, AiReviewPostDraft, DailyReviewAiStatus};
use crate::models::daily_review::{DailyReviewFeedItem, DailyReviewFeedQuery};
use crate::models::daily_review::{DailyReviewFeedResponse, DailyReviewImportance};
use crate::models::daily_review::{DailyReviewItemKind, DailyReviewItemOrigin};
use crate::models::daily_review::{DailyReviewMetric, DailyReviewPromptInput};
use crate::models::daily_review::{DailyReviewReadResult, DailyReviewRun, DailyReviewRunResult};
use crate::models::daily_review::{DailyReviewRunStatus, DailyReviewSettings, DailyReviewSource};
use crate::models::daily_review::{DailyReviewTrigger, DailyReviewUserContext, MetricTone};
use crate::models::daily_review::{ReviewAnnouncementBrief, ReviewDividendPlanBrief};
use crate::models::inference::{DAILY_REVIEW_TIMEOUT, DAILY_REVIEW_TIMEOUT_MESSAGE};
use crate::models::market::announcements::{AnnouncementImportance, OfficialAnnouncement};
use crate::models::market::dividend_plans::{DividendPlan, PlanStage};
use crate::ports::market::{AnnouncementReader, DividendPlanReader};
use crate::ports::{ai_account::DailyReviewAccount, analysis::AnalysisExecutor};
use crate::{AppError, AppResult};
use chrono::{DateTime, Days, NaiveDate, Timelike, Utc};
use std::collections::BTreeSet;
use uuid::Uuid;
pub(crate) struct DailyReviewService<'a, A: DailyReviewAccount> {
    db: &'a A,
    server: Option<&'a ServerOpenAi>,
}
impl<'a, A: DailyReviewAccount> DailyReviewService<'a, A> {
    pub fn new(db: &'a A, server: Option<&'a ServerOpenAi>) -> Self {
        Self { db, server }
    }
    pub fn feed(&self, query: &DailyReviewFeedQuery) -> AppResult<DailyReviewFeedResponse> {
        let runs = self.db.daily_review_runs(14)?;
        let (items, has_more, next_before) = self.db.daily_review_items(query)?;
        Ok(DailyReviewFeedResponse {
            settings: self.db.daily_review_settings()?,
            timezone: self.db.daily_review_timezone()?,
            latest_review_day: runs.first().map(|r| r.review_day.clone()),
            unread_count: self.db.daily_review_unread_count()?,
            runs,
            items,
            has_more,
            next_before,
        })
    }
    pub fn save_settings(&self, settings: &DailyReviewSettings) -> AppResult<DailyReviewSettings> {
        self.db.save_daily_review_settings(settings)
    }
    pub fn mark_read(&self, id: Option<&str>, all: bool) -> AppResult<DailyReviewReadResult> {
        Ok(DailyReviewReadResult {
            ok: true,
            unread_count: self.db.mark_daily_review_read(id, all)?,
        })
    }
    pub fn tracked_symbols(&self) -> AppResult<Vec<String>> {
        let s = self.db.daily_review_settings()?;
        Ok(self
            .db
            .daily_review_context(None, s.scope)?
            .tracked_assets
            .into_iter()
            .map(|a| a.symbol)
            .filter(|s| !s.is_empty())
            .collect())
    }
    pub async fn run_if_due(
        &self,
        now: DateTime<Utc>,
        announcements: &dyn AnnouncementReader,
        dividend_plans: &dyn DividendPlanReader,
        executor: &dyn AnalysisExecutor,
    ) -> AppResult<Option<DailyReviewRun>> {
        let settings = self.db.daily_review_settings()?;
        if !settings.enabled {
            return Ok(None);
        }
        let tz: chrono_tz::Tz = self
            .db
            .daily_review_timezone()?
            .parse()
            .unwrap_or(chrono_tz::Asia::Shanghai);
        let local = now.with_timezone(&tz);
        if (local.hour(), local.minute()) < parse_hhmm(&settings.schedule_time)? {
            return Ok(None);
        }
        let day = local
            .date_naive()
            .checked_sub_days(Days::new(1))
            .unwrap_or_else(|| local.date_naive());
        if self.db.has_daily_review_for_day(&day.to_string())? {
            return Ok(None);
        }
        let ctx = self.db.daily_review_context(Some(day), settings.scope)?;
        if ctx.portfolio.is_none() && ctx.tracked_assets.is_empty() && ctx.watch_signals.is_empty()
        {
            return Ok(None);
        }
        Ok(Some(
            self.run(
                Some(day),
                DailyReviewTrigger::Scheduled,
                announcements,
                dividend_plans,
                executor,
            )
            .await?
            .run,
        ))
    }
    pub async fn run(
        &self,
        requested_day: Option<NaiveDate>,
        trigger: DailyReviewTrigger,
        announcements: &dyn AnnouncementReader,
        dividend_plans: &dyn DividendPlanReader,
        executor: &dyn AnalysisExecutor,
    ) -> AppResult<DailyReviewRunResult> {
        let settings = self.db.daily_review_settings()?;
        let ctx = self
            .db
            .daily_review_context(requested_day, settings.scope)?;
        let rdate = NaiveDate::parse_from_str(&ctx.review_day, "%Y-%m-%d")
            .map_err(|_| AppError::Validation("复盘日期格式无效".into()))?;
        let since = rdate.checked_sub_days(Days::new(3)).unwrap_or(rdate);
        let through = rdate.checked_add_days(Days::new(1)).unwrap_or(rdate);
        let week_out = rdate.checked_add_days(Days::new(7)).unwrap_or(rdate);
        let (mut official, mut seen_a, mut plans, mut seen_p) =
            (Vec::new(), BTreeSet::new(), Vec::new(), BTreeSet::new());
        for a in ctx.tracked_assets.iter().filter(|a| !a.symbol.is_empty()) {
            if let Ok(snap) = announcements.snapshot(&a.symbol) {
                for ann in snap.announcements {
                    if NaiveDate::parse_from_str(&ann.published_on, "%Y-%m-%d")
                        .is_ok_and(|d| d >= since && d <= through)
                        && seen_a.insert(ann.id.clone())
                    {
                        official.push((a.clone(), ann));
                    }
                }
            }
            if let Ok(snap) = dividend_plans.snapshot(&a.symbol) {
                for p in snap.plans {
                    let keep = (p.announced_on >= since && p.announced_on <= through)
                        || p.ex_date.is_some_and(|d| d >= rdate && d <= week_out);
                    if keep
                        && !matches!(p.stage, PlanStage::Cancelled | PlanStage::NoDistribution)
                        && seen_p.insert(format!("{}:{}", p.symbol, p.report_date))
                    {
                        plans.push((a.clone(), p));
                    }
                }
            }
        }
        let (run_id, created_at) = (Uuid::new_v4().to_string(), Utc::now().to_rfc3339());
        let mut items = build_deterministic_items(&run_id, &created_at, &ctx, &official, &plans);
        let prompt_input = DailyReviewPromptInput {
            review_day: ctx.review_day.clone(),
            web_search: settings.web_search,
            portfolio: ctx.portfolio.clone(),
            assets: ctx.tracked_assets.iter().take(25).cloned().collect(),
            announcements: official
                .iter()
                .take(15)
                .map(|(_, ann)| ReviewAnnouncementBrief {
                    symbol: ann.symbol.clone(),
                    stock_name: ann.stock_name.clone(),
                    title: ann.title.clone(),
                    category: ann.category.clone(),
                    published_on: ann.published_on.clone(),
                    source_name: ann.source_name.clone(),
                    source_url: ann.source_url.clone(),
                    importance: format!("{:?}", ann.importance),
                })
                .collect(),
            dividend_plans: plans
                .iter()
                .take(10)
                .map(|(a, p)| ReviewDividendPlanBrief {
                    symbol: p.symbol.clone(),
                    stock_name: a.name.clone(),
                    report_period: p.report_date.to_string(),
                    stage: format!("{:?}", p.stage),
                    cash_per_10: p.cash_per_ten.clone(),
                    ex_dividend_date: p.ex_date.map(|d| d.to_string()),
                    announced_on: p.announced_on.to_string(),
                })
                .collect(),
            watch_signals: ctx.watch_signals.iter().take(10).cloned().collect(),
        };
        let (ai_status, ai_model, degraded_reason, ai_posts) =
            self.run_ai_stage(&prompt_input, executor).await;
        for (i, post) in ai_posts.into_iter().enumerate() {
            items.push(DailyReviewFeedItem {
                id: format!("ai:{}:{i}", ctx.review_day),
                run_id: run_id.clone(),
                review_day: ctx.review_day.clone(),
                origin: if matches!(post.kind, DailyReviewItemKind::ExternalClue) {
                    DailyReviewItemOrigin::WebClue
                } else {
                    DailyReviewItemOrigin::AiReview
                },
                kind: post.kind,
                importance: post.importance,
                title: post.title,
                summary: post.summary,
                body: post.body,
                symbol: post.symbol,
                asset_name: post.asset_name,
                metrics: vec![],
                sources: post.sources,
                tags: post.tags,
                read_at: None,
                created_at: created_at.clone(),
            });
        }
        let run = DailyReviewRun {
            id: run_id,
            review_day: ctx.review_day,
            trigger,
            status: if matches!(ai_status, DailyReviewAiStatus::Completed) {
                DailyReviewRunStatus::Completed
            } else {
                DailyReviewRunStatus::Degraded
            },
            ai_status,
            ai_model,
            degraded_reason,
            item_count: items.len(),
            announcement_count: official.len(),
            created_at,
        };
        self.db.save_daily_review_run(&run, &items)?;
        Ok(DailyReviewRunResult {
            run,
            feed: self.feed(&DailyReviewFeedQuery::default())?,
        })
    }
    async fn run_ai_stage(
        &self,
        prompt_input: &DailyReviewPromptInput,
        executor: &dyn AnalysisExecutor,
    ) -> (
        DailyReviewAiStatus,
        Option<String>,
        Option<String>,
        Vec<AiReviewPostDraft>,
    ) {
        let skip = |st, m, msg: String| (st, m, Some(msg), vec![]);
        let config = match configuration(self.db, self.server) {
            Ok(c) => c,
            Err(e) => {
                return skip(
                    DailyReviewAiStatus::SkippedNoModel,
                    None,
                    format!(
                        "尚未配置可用的 AI 模型（{e}），本次已保留昨日持仓事实与官方公告动态。"
                    ),
                )
            }
        };
        let api_key = match frozen_credentials(self.db, self.server, &config) {
            Ok(k) => k,
            Err(e) => {
                return skip(
                    DailyReviewAiStatus::SkippedNoModel,
                    Some(config.model),
                    format!("模型凭据暂不可用（{e}），本次已保留昨日持仓事实与官方公告动态。"),
                )
            }
        };
        let model = config.model.clone();
        match self
            .db
            .without_account_lock(tokio::time::timeout(
                DAILY_REVIEW_TIMEOUT,
                executor.daily_review(config, api_key, prompt_input.clone()),
            ))
            .await
        {
            Ok(Ok(Ok(o))) if o.posts.is_empty() => skip(
                DailyReviewAiStatus::Empty,
                Some(o.model_name),
                "AI 未生成额外复盘条目，已保留昨日持仓与官方公告动态。".into(),
            ),
            Ok(Ok(Ok(o))) => (
                DailyReviewAiStatus::Completed,
                Some(o.model_name),
                (!o.warnings.is_empty()).then(|| o.warnings.join("；")),
                o.posts,
            ),
            Ok(Ok(Err(e))) => skip(
                DailyReviewAiStatus::Failed,
                Some(model),
                format!("AI 每日复盘生成失败（{e}），已保留昨日持仓事实与官方公告动态。"),
            ),
            Ok(Err(_)) => skip(
                DailyReviewAiStatus::Failed,
                Some(model),
                DAILY_REVIEW_TIMEOUT_MESSAGE.into(),
            ),
            Err(e) => skip(
                DailyReviewAiStatus::Failed,
                Some(model),
                format!("复盘执行协调失败：{e}"),
            ),
        }
    }
}
fn tone_of(v: f64) -> MetricTone {
    if v > 0.0 {
        MetricTone::Positive
    } else if v < 0.0 {
        MetricTone::Negative
    } else {
        MetricTone::Neutral
    }
}
fn sign_of(v: f64) -> &'static str {
    if v > 0.0 {
        "+"
    } else {
        ""
    }
}
fn metric(label: &str, value: String, tone: MetricTone, sensitive: bool) -> DailyReviewMetric {
    DailyReviewMetric {
        label: label.into(),
        value,
        tone,
        sensitive,
    }
}
fn build_deterministic_items(
    run_id: &str,
    created_at: &str,
    ctx: &DailyReviewUserContext,
    official: &[(ReviewTrackedAsset, OfficialAnnouncement)],
    plans: &[(ReviewTrackedAsset, DividendPlan)],
) -> Vec<DailyReviewFeedItem> {
    let mut items = Vec::new();
    let day = &ctx.review_day;
    let item =
        |id: String, kind, origin, importance, (title, summary, body): (String, String, String)| {
            DailyReviewFeedItem {
                id,
                run_id: run_id.into(),
                review_day: day.clone(),
                kind,
                origin,
                importance,
                title,
                summary,
                body,
                symbol: None,
                asset_name: None,
                metrics: vec![],
                sources: vec![],
                tags: vec![],
                read_at: None,
                created_at: created_at.into(),
            }
        };
    if let Some(s) = &ctx.portfolio {
        let mut metrics = Vec::new();
        if let Some(v) = s.total_assets {
            metrics.push(metric(
                "总资产",
                format!("{} {v:.2}", s.base_currency),
                MetricTone::Neutral,
                true,
            ));
        }
        if let Some(c) = s.previous_day_change {
            let pct = s
                .previous_day_change_pct
                .map(|p| format!(" ({}{p:.2}%)", sign_of(c)))
                .unwrap_or_default();
            metrics.push(metric(
                "单日变动",
                format!("{}{c:.2} {}{pct}", sign_of(c), s.base_currency),
                tone_of(c),
                true,
            ));
        }
        if let Some(v) = s.net_assets {
            metrics.push(metric(
                "净资产",
                format!("{} {v:.2}", s.base_currency),
                MetricTone::Neutral,
                true,
            ));
        }
        let headline = match (s.previous_day_change, s.previous_day_change_pct) {
            (Some(d), Some(p)) if d > 0.0 => format!("{day} 组合收盘小计：上涨 +{p:.2}%"),
            (Some(d), Some(p)) if d < 0.0 => format!("{day} 组合收盘小计：回落 {p:.2}%"),
            (Some(_), _) => format!("{day} 组合收盘小计：整体持平"),
            _ => format!("{day} 组合估值状态汇总"),
        };
        let mut lines = vec![if !s.missing_fx.is_empty() {
            format!(
                "汇率缺失提醒：{} 缺少可用汇率，总资产暂未纳入合并计算。",
                s.missing_fx.join("、")
            )
        } else if s.carried {
            "当日无新的行情或账本确认记录，沿用前一有效估值口径。".into()
        } else {
            format!("按 {day} 收盘与最新确认估值汇总，已同步纳入昨日复盘基线。")
        }];
        let movers: Vec<String> = ctx
            .tracked_assets
            .iter()
            .filter(|a| a.in_portfolio && a.day_change_pct.is_some())
            .take(5)
            .map(|a| {
                let p = a.day_change_pct.unwrap_or(0.0);
                format!("{} {}{p:.2}%", a.name, sign_of(p))
            })
            .collect();
        if !movers.is_empty() {
            lines.push(format!("主要持仓表现：{}", movers.join(" · ")));
        }
        let mut it = item(
            format!("fact:portfolio:{day}"),
            DailyReviewItemKind::PortfolioSummary,
            DailyReviewItemOrigin::DeterministicFact,
            DailyReviewImportance::High,
            (headline, lines[0].clone(), lines.join("\n")),
        );
        it.metrics = metrics;
        it.tags = vec!["昨日盘面".into(), "账本事实".into()];
        items.push(it);
    }
    let mut moved: Vec<&ReviewTrackedAsset> = ctx
        .tracked_assets
        .iter()
        .filter(|a| {
            a.in_portfolio
                && (a.day_change_pct.is_some_and(|p| p.abs() >= 2.0)
                    || matches!(a.change_kind.as_str(), "added" | "removed"))
        })
        .collect();
    moved.sort_by(|a, b| {
        b.day_change_pct
            .unwrap_or(0.0)
            .abs()
            .total_cmp(&a.day_change_pct.unwrap_or(0.0).abs())
    });
    for a in moved.into_iter().take(5) {
        let p = a.day_change_pct.unwrap_or(0.0);
        let title = match a.change_kind.as_str() {
            "added" => format!("新增持仓：{}", a.name),
            "removed" => format!("已清仓/移出：{}", a.name),
            _ => format!("{} 单日波动 {}{p:.2}%", a.name, sign_of(p)),
        };
        let mut metrics = Vec::new();
        if let Some(v) = a.day_change_pct {
            metrics.push(metric(
                "单日涨跌",
                format!("{}{v:.2}%", sign_of(v)),
                tone_of(v),
                false,
            ));
        }
        if let Some(v) = a.day_change_amount {
            metrics.push(metric(
                "估值变动",
                format!("{}{v:.2}", sign_of(v)),
                tone_of(v),
                true,
            ));
        }
        if let Some(w) = a.weight_pct {
            metrics.push(metric(
                "当前仓位",
                format!("{w:.1}%"),
                MetricTone::Neutral,
                false,
            ));
        }
        let code = if a.symbol.is_empty() {
            a.asset_class.as_str()
        } else {
            a.symbol.as_str()
        };
        let summary = format!(
            "{}（{code}）在 {day} 估值日记录显著变动，当前组合占比 {}。",
            a.name,
            a.weight_pct
                .map_or_else(|| "未知".into(), |w| format!("{w:.1}%"))
        );
        let mut it = item(
            format!(
                "fact:move:{day}:{}",
                if a.symbol.is_empty() {
                    &a.name
                } else {
                    &a.symbol
                }
            ),
            DailyReviewItemKind::HoldingMove,
            DailyReviewItemOrigin::DeterministicFact,
            if p.abs() >= 4.0 {
                DailyReviewImportance::High
            } else {
                DailyReviewImportance::Medium
            },
            (title, summary.clone(), summary),
        );
        it.symbol = (!a.symbol.is_empty()).then(|| a.symbol.clone());
        it.asset_name = Some(a.name.clone());
        it.metrics = metrics;
        it.tags = vec!["持仓异动".into(), a.asset_class.clone()];
        items.push(it);
    }
    let mut anns: Vec<_> = official.iter().collect();
    anns.sort_by(|a, b| {
        (a.1.importance as u8)
            .cmp(&(b.1.importance as u8))
            .then_with(|| b.1.published_at.cmp(&a.1.published_at))
    });
    for (asset, ann) in anns.into_iter().take(12) {
        let rel = if asset.in_portfolio {
            "持仓标的"
        } else {
            "自选标的"
        };
        let summary = format!(
            "{rel} {}（{}）于 {} 通过{}发布「{}」公告。",
            ann.stock_name, ann.symbol, ann.published_on, ann.source_name, ann.category
        );
        let imp = match ann.importance {
            AnnouncementImportance::High => DailyReviewImportance::High,
            AnnouncementImportance::Medium => DailyReviewImportance::Medium,
            AnnouncementImportance::Normal => DailyReviewImportance::Normal,
        };
        let mut it = item(
            format!("filing:{day}:{}", ann.id),
            DailyReviewItemKind::OfficialAnnouncement,
            DailyReviewItemOrigin::OfficialFiling,
            imp,
            (
                format!("{}：{}", ann.stock_name, ann.title),
                summary.clone(),
                format!("{summary}\n公告全文见官方披露链接。"),
            ),
        );
        it.symbol = Some(ann.symbol.clone());
        it.asset_name = Some(ann.stock_name.clone());
        it.created_at = ann.published_at.clone();
        it.sources = vec![DailyReviewSource {
            label: ann.title.clone(),
            url: ann.source_url.clone(),
            publisher: ann.source_name.clone(),
            published_on: ann.published_on.clone(),
        }];
        it.tags = vec![rel.into(), ann.category.clone(), ann.source_name.clone()];
        items.push(it);
    }
    for (asset, plan) in plans.iter().take(6) {
        let stage = match plan.stage {
            PlanStage::Preannounced => "预披露",
            PlanStage::Proposed => "董事会预案",
            PlanStage::Approved => "股东大会通过",
            PlanStage::Scheduled => "即将实施分配",
            PlanStage::Cancelled => "已取消",
            PlanStage::NoDistribution => "不分配",
            PlanStage::Unknown => "分红动态",
        };
        let cash = plan.cash_per_ten.as_deref().map_or_else(
            || "金额待披露".into(),
            |c| format!("每 10 股派 {c} 元（税前）"),
        );
        let ex = plan
            .ex_date
            .map(|d| format!("，除权除息日 {d}"))
            .unwrap_or_default();
        let period = plan.report_date.to_string();
        let summary = format!(
            "{}（{}）{period} 分红计划处于「{stage}」阶段：{cash}{ex}。",
            asset.name, plan.symbol
        );
        let mut it = item(
            format!("dividend:{day}:{}:{period}", plan.symbol),
            DailyReviewItemKind::DividendUpdate,
            DailyReviewItemOrigin::OfficialFiling,
            if matches!(plan.stage, PlanStage::Scheduled) {
                DailyReviewImportance::High
            } else {
                DailyReviewImportance::Medium
            },
            (
                format!("{} 分红动态：{stage}", asset.name),
                summary.clone(),
                summary,
            ),
        );
        it.symbol = Some(plan.symbol.clone());
        it.asset_name = Some(asset.name.clone());
        it.metrics = vec![metric("方案", cash, MetricTone::Positive, false)];
        it.sources = plan
            .sources
            .iter()
            .take(2)
            .map(|url| DailyReviewSource {
                label: format!("{} 分红方案数据源", asset.name),
                url: url.clone(),
                publisher: "公开分红计划".into(),
                published_on: plan.announced_on.to_string(),
            })
            .collect();
        it.tags = vec!["分红计划".into(), stage.into()];
        items.push(it);
    }
    for s in ctx.watch_signals.iter().filter(|s| s.alert).take(6) {
        let mut it = item(
            format!("watch:{day}:{}", s.symbol),
            DailyReviewItemKind::WatchSignal,
            DailyReviewItemOrigin::DeterministicFact,
            DailyReviewImportance::High,
            (
                format!("买点观察触发：{}（{}）", s.name, s.symbol),
                s.summary.clone(),
                format!(
                    "观测日期 {}：{}。观察信号仅用于研究提醒，不构成自动交易决定。",
                    s.day, s.summary
                ),
            ),
        );
        it.symbol = Some(s.symbol.clone());
        it.asset_name = Some(s.name.clone());
        it.tags = vec!["买点观察".into(), "信号触发".into()];
        items.push(it);
    }
    items
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;
    use crate::models::{
        connection::ModelConfig,
        daily_review::{AiReviewOutcome, AiReviewPostDraft},
        market::{
            announcements::{AnnouncementSnapshot, OfficialAnnouncement},
            dividend_plans::PlanSnapshot,
        },
        portfolio::HoldingInput,
        provider::ModelProviderKind,
    };
    use chrono::TimeZone;

    struct FakeAnnouncements {
        snap: AnnouncementSnapshot,
    }
    impl AnnouncementReader for FakeAnnouncements {
        fn snapshot(&self, symbol: &str) -> AppResult<AnnouncementSnapshot> {
            if symbol == "600519.SS" {
                Ok(self.snap.clone())
            } else {
                Ok(AnnouncementSnapshot::default())
            }
        }
    }

    struct EmptyPlans;
    impl DividendPlanReader for EmptyPlans {
        fn snapshot(&self, _symbol: &str) -> AppResult<PlanSnapshot> {
            Ok(PlanSnapshot::default())
        }
    }

    struct FakeExecutor {
        fail: bool,
    }
    #[async_trait::async_trait]
    impl AnalysisExecutor for FakeExecutor {
        async fn daily_review(
            &self,
            _config: ModelConfig,
            _api_key: Option<String>,
            input: DailyReviewPromptInput,
        ) -> AppResult<AiReviewOutcome> {
            if self.fail {
                return Err(AppError::Model("model down".into()));
            }
            assert_eq!(input.review_day, "2026-11-20");
            assert_eq!(input.announcements.len(), 1);
            Ok(AiReviewOutcome {
                posts: vec![AiReviewPostDraft {
                    kind: DailyReviewItemKind::AiInsight,
                    importance: DailyReviewImportance::High,
                    title: "茅台分红公告与仓位回顾".into(),
                    summary: "中期利润分配公告兑现，符合红利策略要求。".into(),
                    body: "详细分析...".into(),
                    symbol: Some("600519.SS".into()),
                    asset_name: Some("贵州茅台".into()),
                    tags: vec!["AI复盘".into()],
                    sources: Vec::new(),
                }],
                model_name: "fixture-model".into(),
                warnings: Vec::new(),
                web_sources_used: 0,
            })
        }
    }

    fn seed_db_with_holding() -> Database {
        crate::secrets::use_test_master_key();
        let db = Database::test();
        db.ensure_daily(&crate::models::daily::EnsureInput {
            timezone: "Asia/Shanghai".into(),
        })
        .unwrap();
        let input: HoldingInput = serde_json::from_value(serde_json::json!({
            "symbol": "600519.SS",
            "name": "贵州茅台",
            "assetClass": "股票",
            "marketValue": 150000.0,
            "costBasis": 140000.0,
            "targetPct": 20.0,
            "currency": "CNY",
            "fxRateToBase": null,
            "valuationDate": "2026-11-20",
            "fxRateSource": "",
            "fxRateObservedOn": ""
        }))
        .unwrap();
        db.add_holding(&input).unwrap();
        db.save_model_configuration(
            ModelProviderKind::OpenaiResponses,
            "https://example.test/v1",
            "fixture-model",
            Some("sk-test"),
        )
        .unwrap();
        db
    }

    fn sample_announcements() -> FakeAnnouncements {
        FakeAnnouncements {
            snap: AnnouncementSnapshot {
                announcements: vec![OfficialAnnouncement {
                    id: "cninfo:888".into(),
                    symbol: "600519.SS".into(),
                    stock_name: "贵州茅台".into(),
                    title: "关于2026年中期利润分配方案的公告".into(),
                    category: "分红派息".into(),
                    published_on: "2026-11-20".into(),
                    published_at: "2026-11-20T10:30:00+00:00".into(),
                    source_name: "巨潮资讯网".into(),
                    source_url: "https://static.cninfo.com.cn/finalpage/888.PDF".into(),
                    importance: AnnouncementImportance::High,
                }],
                attempted_at: Some("2026-11-21T00:00:00+00:00".into()),
                fetched_at: Some("2026-11-21T00:00:00+00:00".into()),
                refresh_failed: false,
            },
        }
    }

    #[tokio::test]
    async fn scheduled_run_respects_time_generates_mixed_feed_and_runs_once_per_day() {
        let db = seed_db_with_holding();
        let service = DailyReviewService::new(&db, None);
        let ann = sample_announcements();
        let exec = FakeExecutor { fail: false };

        let before = chrono_tz::Asia::Shanghai
            .with_ymd_and_hms(2026, 11, 21, 7, 10, 0)
            .unwrap()
            .with_timezone(&Utc);
        assert!(service
            .run_if_due(before, &ann, &EmptyPlans, &exec)
            .await
            .unwrap()
            .is_none());

        let after = chrono_tz::Asia::Shanghai
            .with_ymd_and_hms(2026, 11, 21, 7, 35, 0)
            .unwrap()
            .with_timezone(&Utc);
        let run = service
            .run_if_due(after, &ann, &EmptyPlans, &exec)
            .await
            .unwrap()
            .expect("should run once after 07:30");
        assert_eq!(run.review_day, "2026-11-20");
        assert_eq!(run.status, DailyReviewRunStatus::Completed);
        assert_eq!(run.announcement_count, 1);

        assert!(service
            .run_if_due(after, &ann, &EmptyPlans, &exec)
            .await
            .unwrap()
            .is_none());

        let feed = service.feed(&DailyReviewFeedQuery::default()).unwrap();
        assert!(feed
            .items
            .iter()
            .any(|i| i.kind == DailyReviewItemKind::OfficialAnnouncement));
        assert!(feed
            .items
            .iter()
            .any(|i| i.kind == DailyReviewItemKind::AiInsight));
    }

    #[tokio::test]
    async fn degrades_gracefully_when_ai_fails_while_keeping_official_filings() {
        let db = seed_db_with_holding();
        let service = DailyReviewService::new(&db, None);
        let ann = sample_announcements();
        let exec = FakeExecutor { fail: true };

        let result = service
            .run(
                Some(NaiveDate::from_ymd_opt(2026, 11, 20).unwrap()),
                DailyReviewTrigger::Manual,
                &ann,
                &EmptyPlans,
                &exec,
            )
            .await
            .unwrap();
        assert_eq!(result.run.status, DailyReviewRunStatus::Degraded);
        assert_eq!(result.run.ai_status, DailyReviewAiStatus::Failed);
        assert!(result.run.degraded_reason.is_some());
        assert!(result
            .feed
            .items
            .iter()
            .any(|i| i.kind == DailyReviewItemKind::OfficialAnnouncement));
    }

    #[tokio::test]
    async fn scheduled_run_skips_brand_new_empty_accounts_without_mutating_revision() {
        let db = Database::test();
        let before_rev = db.revision().unwrap();
        let service = DailyReviewService::new(&db, None);
        let ann = sample_announcements();
        let exec = FakeExecutor { fail: false };
        let after = chrono_tz::Asia::Shanghai
            .with_ymd_and_hms(2026, 11, 21, 9, 0, 0)
            .unwrap()
            .with_timezone(&Utc);
        assert!(service
            .run_if_due(after, &ann, &EmptyPlans, &exec)
            .await
            .unwrap()
            .is_none());
        assert_eq!(db.revision().unwrap(), before_rev);
    }
}
