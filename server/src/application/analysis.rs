//! Freeze authorized sources, validate the preview, execute, and persist the result.
use super::model_settings::{configuration, configured_model_key, ServerOpenAi};
use crate::models::analysis::{AnalysisPreview, AnalysisRequest, AnalysisResult};
use crate::models::{accounting::analysis::AuthorizedFinancialContext, connection::ModelConfig};
use crate::models::{provider::ModelProviderKind, research::ResearchEvidence};
use crate::ports::ai_account::{AnalysisAccount, ModelConfiguration};
use crate::ports::analysis::AnalysisExecutor;
use crate::{context, evidence::search_evidence, AppError, AppResult};
use std::collections::HashSet;
pub(crate) struct AnalysisService<'a, A: AnalysisAccount> {
    db: &'a A,
    server: Option<&'a ServerOpenAi>,
}
st! { struct PreparedAnalysis { config: ModelConfig, context: context::BuiltContext, evidence_candidates: Vec<ResearchEvidence> } }
impl<'a, A: AnalysisAccount> AnalysisService<'a, A> {
    pub fn new(db: &'a A, server: Option<&'a ServerOpenAi>) -> Self {
        Self { db, server }
    }
    fn prepare(&self, request: &AnalysisRequest) -> AppResult<PreparedAnalysis> {
        request.validate()?;
        let config = configuration(self.db, self.server)?;
        let methodology = self.db.investment_methodology()?;
        let financial = self.db.financial_context(&request.context_selection)?;
        let evidence_candidates = relevant_evidence(self.db, request, &financial)?;
        let memory_notes = if request.context_selection.include_memory {
            self.db.active_memory_notes()?
        } else {
            Vec::new()
        };
        let built_context = context::ContextBuilder::from_financial(
            request,
            &financial,
            &context::ContextSources {
                methodology: Some(&methodology.prompt),
                evidence_candidates: &evidence_candidates,
                memory_notes: &memory_notes,
            },
        );
        Ok(PreparedAnalysis {
            config,
            context: built_context,
            evidence_candidates,
        })
    }
    pub fn preview(&self, request: &AnalysisRequest) -> AppResult<AnalysisPreview> {
        let prepared = self.prepare(request)?;
        Ok(context::ContextBuilder::preview(
            request,
            prepared.context,
            prepared.config.provider,
            prepared.config.model,
            prepared.evidence_candidates,
        ))
    }
    pub async fn execute(
        &self,
        request: AnalysisRequest,
        executor: &dyn AnalysisExecutor,
    ) -> AppResult<AnalysisResult> {
        self.execute_with_events(request, executor, None).await
    }
    pub async fn execute_stream(
        &self,
        request: AnalysisRequest,
        executor: &dyn AnalysisExecutor,
        events: crate::ports::analysis::EventSender,
    ) -> AppResult<AnalysisResult> {
        let _lock = self.db.lock_account()?;
        self.execute_with_events(request, executor, Some(events))
            .await
    }
    async fn execute_with_events(
        &self,
        request: AnalysisRequest,
        executor: &dyn AnalysisExecutor,
        events: Option<crate::ports::analysis::EventSender>,
    ) -> AppResult<AnalysisResult> {
        let prepared = self.prepare(&request)?;
        let config = prepared.config;
        reject!(
            request.preview_revision.as_deref() != Some(prepared.context.revision.as_str()),
            "本地数据或上下文选择已变化，请重新预览后再确认分析"
        );
        let api_key = frozen_credentials(self.db, self.server, &config)?;
        let execution = async {
            if let Some(events) = events {
                executor
                    .execute_stream(config, api_key, request.clone(), prepared.context, events)
                    .await
            } else {
                executor
                    .execute(config, api_key, request.clone(), prepared.context)
                    .await
            }
        };
        let result = self
            .db
            .without_account_lock(tokio::time::timeout(
                crate::models::inference::ANALYSIS_TIMEOUT,
                execution,
            ))
            .await?
            .unwrap_or_else(|_| {
                Err(AppError::Model(
                    crate::models::inference::ANALYSIS_TIMEOUT_MESSAGE.into(),
                ))
            })?;
        self.db.save_analysis(&result, &request.question)?;
        Ok(result)
    }
}
/// Freeze credentials and their destination under the account lock; another device
/// may change its model settings while the model runs without the lock.
pub(super) fn frozen_credentials(
    db: &impl ModelConfiguration,
    server: Option<&ServerOpenAi>,
    config: &ModelConfig,
) -> AppResult<Option<String>> {
    match config.provider {
        ModelProviderKind::CodexBridge => Ok(Some(super::codex_bridge::id(db)?)),
        ModelProviderKind::Antigravity => {
            if config.base_url != crate::models::provider::ANTIGRAVITY_BASE_URL {
                return Err(AppError::Validation("Antigravity 原生模型地址无效".into()));
            }
            Ok(None)
        }
        _ => {
            crate::models::endpoint::validate_endpoint(&config.base_url)?;
            Ok(Some(configured_model_key(db, config, server)?))
        }
    }
}
fn relevant_evidence(
    db: &impl AnalysisAccount,
    request: &AnalysisRequest,
    financial: &AuthorizedFinancialContext,
) -> AppResult<Vec<ResearchEvidence>> {
    if !request.context_selection.include_evidence {
        return Ok(Vec::new());
    }
    let mut items = db.research_evidence()?;
    let existing = items
        .iter()
        .map(|item| (item.source_url.clone(), item.claim.clone()))
        .collect::<HashSet<_>>();
    items.extend(
        db.automatic_research_evidence()?
            .into_iter()
            .filter(|item| !existing.contains(&(item.source_url.clone(), item.claim.clone()))),
    );
    let board = db.watch_board(
        chrono::Utc::now()
            .with_timezone(&chrono_tz::Asia::Shanghai)
            .date_naive(),
    )?;
    let mut companies = board
        .rows
        .iter()
        .map(|row| (row.entry.input.name.clone(), row.entry.input.symbol.clone()))
        .collect::<Vec<_>>();
    if request.context_selection.include_holdings {
        companies.extend(financial.companies.clone());
    }
    companies.extend(
        items
            .iter()
            .filter(|item| !item.asset_name.trim().is_empty())
            .map(|item| (item.asset_name.clone(), String::new())),
    );
    let mut questions = context::discussion::retrieval_questions(request);
    if context::discussion::is_general_finance_question(&request.question) {
        questions.truncate(1);
    }
    let subject_question = questions.iter().find(|question| {
        !context::discussion::explicit_market_symbols(question).is_empty()
            || companies
                .iter()
                .any(|(name, symbol)| context::discussion::mentions_company(question, name, symbol))
    });
    if let Some(question) = subject_question {
        companies.extend(
            context::discussion::explicit_market_symbols(question)
                .into_iter()
                .map(|symbol| (String::new(), symbol)),
        );
    }
    let subjects = companies
        .into_iter()
        .filter(|(name, symbol)| {
            subject_question.is_some_and(|question| {
                context::discussion::mentions_company(question, name, symbol)
            })
        })
        .collect::<Vec<_>>();
    let query = if let Some(subject) = subject_question {
        format!("{} {}", request.question, subject)
    } else {
        let holdings = financial
            .companies
            .iter()
            .map(|(name, symbol)| format!("{name} {symbol}"))
            .collect::<Vec<_>>()
            .join(" ");
        format!("{} {}", request.question, holdings)
    };
    if !subjects.is_empty() {
        items.retain(|item| {
            let attachments = item
                .attachments
                .iter()
                .map(|file| format!("{} {}", file.name, file.extracted_text))
                .collect::<Vec<_>>()
                .join(" ");
            let identity = format!(
                "{} {} {} {} {}",
                item.asset_name, item.title, item.claim, item.notes, attachments
            );
            subjects.iter().any(|(name, symbol)| {
                context::discussion::mentions_company(&identity, name, symbol)
            })
        });
    }
    let mut watch = Vec::new();
    for row in board.rows {
        if !subjects.iter().any(|(name, symbol)| {
            (!symbol.is_empty() && *symbol == row.entry.input.symbol)
                || *name == row.entry.input.name
        }) {
            continue;
        }
        let Some(observation) = row.latest else {
            continue;
        };
        let Some(source_url) = observation.sources.first() else {
            continue;
        };
        let week = board
            .weekly
            .iter()
            .filter(|v| v.symbol == observation.symbol)
            .collect::<Vec<_>>();
        let mut saved_rules = Vec::new();
        let week_rows = week
            .iter()
            .map(|v| {
                let index = saved_rules
                    .iter()
                    .position(|rules| *rules == v.rules)
                    .unwrap_or_else(|| {
                        saved_rules.push(v.rules);
                        saved_rules.len() - 1
                    });
                serde_json::json!([
                    v.observed_on,
                    v.status,
                    v.price,
                    v.yield_pct,
                    v.daily.as_ref().and_then(|b| b.distance_pct),
                    v.weekly.as_ref().and_then(|b| b.distance_pct),
                    index
                ])
            })
            .collect::<Vec<_>>();
        let rule_rows = saved_rules
            .iter()
            .map(|r| {
                serde_json::json!([
                    r.min_yield_bps,
                    r.daily.reference,
                    r.daily.mode,
                    r.daily.offset_bps,
                    r.weekly.reference,
                    r.weekly.mode,
                    r.weekly.offset_bps
                ])
            })
            .collect::<Vec<_>>();
        let model_facts = serde_json::json!({
            "symbol":observation.symbol,"observedOn":observation.observed_on,"rules":observation.rules,
            "yieldMatchesRule":observation.yield_matches_rule,"price":observation.price,
            "dividendPerShare":observation.dividend_per_share,"yieldPct":observation.yield_pct,
            "dividendBasis":observation.dividend_basis,"dividendEvents":observation.dividend_events,
            "daily":observation.daily,"weekly":observation.weekly,"status":observation.status,"issues":observation.issues,
            "thisWeek":{
                "columns":["date","status","price","yieldPct","dailyDistancePct","weeklyDistancePct","ruleIndex"],
                "rows":week_rows,
                "ruleColumns":["minYieldBps","dailyReference","dailyMode","dailyOffsetBps","weeklyReference","weeklyMode","weeklyOffsetBps"],
                "rules":rule_rows
            }
        });
        let facts = serde_json::json!({
            "kind":"mario_watch_observation_v1",
            "modelFacts":model_facts,
            "originalFacts":{"latest":observation,"thisWeek":week}
        });
        watch.push(ResearchEvidence {
            id: format!("watch-{}-{}",observation.symbol,observation.observed_on),
            asset_name: row.entry.input.name.clone(), category: String::new(), title: format!("{} 收盘买点观察",row.entry.input.name),
            publisher: "Yahoo Finance / 东方财富；Mario 确定性计算".into(), source_url: source_url.clone(),
            source_tier: "二手来源".into(), evidence_type: "watch_observation".into(), stance: "neutral".into(),
            as_of_date: observation.observed_on.clone(),
            claim: serde_json::to_string(&facts)?,
            notes: format!("当前规则：{}。历史记录按各自保存的规则解释。技术价格为供应商调整收盘归一至当前价格，周线含未结束周。信号不证明低估、基本面稳定或分红持续性；公司分红不等于个人到账。原始来源：{}",observation.rules.description(),observation.sources.join("\n")), active: true, captured_at: observation.checked_at, attachments: Vec::new(),
        });
    }
    watch.truncate(crate::evidence::ANALYSIS_EVIDENCE_LIMIT);
    watch.extend(search_evidence(
        &query,
        &items,
        crate::evidence::ANALYSIS_EVIDENCE_LIMIT - watch.len(),
    ));
    Ok(watch)
}
