//! Persistence adapters for the narrow capabilities consumed by AI use cases.
use super::settings::ai::AiSetting;
use crate::db::Database;
use crate::models::{
    accounting::analysis::AuthorizedFinancialContext,
    analysis as am,
    connection::ModelConfig,
    daily::HistoryQuery,
    daily_review as dr, memory as mm,
    methodology::InvestmentMethodology,
    provider::ModelProviderKind,
    research::ResearchEvidence,
    watch::{WatchBoard, WatchStatus},
};
use crate::ports::ai_account::{
    AnalysisAccount, DailyReviewAccount, MemoryAccount, ModelConfiguration, ModelSettingsStore,
    UserAnalysisSources,
};
use crate::AppResult;
impl ModelConfiguration for Database {
    fwd! { Database; fn model_config(&self) -> AppResult<ModelConfig>; }
    fn model_source(&self) -> AppResult<Option<String>> {
        self.ai_setting(AiSetting::Source)
    }
    fn selected_server_model(&self) -> AppResult<Option<String>> {
        self.ai_setting(AiSetting::ServerModel)
    }
    fn model_key_binding(&self) -> AppResult<Option<String>> {
        self.ai_setting(AiSetting::KeyBinding)
    }
    fn model_credential(&self) -> AppResult<String> {
        self.model_secret()
    }
    fn bridge_id(&self) -> AppResult<Option<String>> {
        self.ai_setting(AiSetting::Bridge)
    }
}
impl ModelSettingsStore for Database {
    fwd! { Database;
        fn revision(&self) -> AppResult<String>;
        fn save_model_configuration(&self, p: ModelProviderKind, u: &str, m: &str, k: Option<&str>) -> AppResult<()>;
        fn save_server_model(&self, m: &str) -> AppResult<()>;
    }
    fn set_bridge_id(&self, id: &str) -> AppResult<()> {
        self.set_ai_setting(AiSetting::Bridge, id)
    }
    fn clear_bridge_id(&self) -> AppResult<()> {
        self.delete_ai_setting(AiSetting::Bridge)
    }
    fn remove_model_credential(&self) -> AppResult<()> {
        self.remove_model_secret()
    }
}
impl UserAnalysisSources for Database {
    fwd! { Database;
        fn investment_methodology(&self) -> AppResult<InvestmentMethodology>;
        fn research_evidence(&self) -> AppResult<Vec<ResearchEvidence>>;
        fn watch_board(&self, d: chrono::NaiveDate) -> AppResult<WatchBoard>;
    }
    fn financial_context(&self, s: &am::ContextSelection) -> AppResult<AuthorizedFinancialContext> {
        Ok(AuthorizedFinancialContext::from_snapshot(
            &Database::snapshot(self)?,
            s.include_profile,
            s.include_holdings,
        ))
    }
}
impl AnalysisAccount for Database {
    fwd! { Database;
        fn active_memory_notes(&self) -> AppResult<Vec<mm::MemoryNote>>;
        fn automatic_research_evidence(&self) -> AppResult<Vec<ResearchEvidence>>;
        fn save_analysis(&self, r: &am::AnalysisResult, q: &str) -> AppResult<()>;
    }
}
impl MemoryAccount for Database {
    fwd! { Database;
        fn analysis_settings(&self) -> AppResult<am::AnalysisSettings>;
        fn undreamed_analyses(&self) -> AppResult<(Vec<mm::DreamSourceAnalysis>, usize)>;
        fn memory_notes(&self) -> AppResult<Vec<mm::MemoryNote>>;
        fn active_memory_notes(&self) -> AppResult<Vec<mm::MemoryNote>>;
        fn dream_state(&self) -> AppResult<mm::DreamState>;
        fn set_memory_status(&self, id: &str, a: bool) -> AppResult<mm::MemoryNote>;
        fn delete_memory(&self, id: &str) -> AppResult<()>;
        fn apply_dream(&self, i: &mm::DreamInput, ops: &[mm::AcceptedOperation], rej: Vec<String>) -> AppResult<mm::DreamSummary>;
    }
}
fn tracked(
    h: &crate::models::portfolio::Holding,
    mv: Option<f64>,
    weight: Option<f64>,
    change: &str,
) -> dr::ReviewTrackedAsset {
    dr::ReviewTrackedAsset {
        symbol: h.symbol.clone(),
        name: h.name.clone(),
        asset_class: h.asset_class.clone(),
        in_portfolio: true,
        currency: h.currency.clone(),
        market_value: mv,
        weight_pct: weight,
        unrealized_pnl_pct: (h.cost_basis > 0.0)
            .then(|| ((h.market_value - h.cost_basis) / h.cost_basis) * 100.0),
        change_kind: change.into(),
        valuation_date: h.valuation_date.clone(),
        ..Default::default()
    }
}
impl DailyReviewAccount for Database {
    fwd! { Database;
        fn daily_review_settings(&self) -> AppResult<dr::DailyReviewSettings>;
        fn save_daily_review_settings(&self, s: &dr::DailyReviewSettings) -> AppResult<dr::DailyReviewSettings>;
        fn daily_review_runs(&self, limit: usize) -> AppResult<Vec<dr::DailyReviewRun>>;
        fn has_daily_review_for_day(&self, d: &str) -> AppResult<bool>;
        fn daily_review_unread_count(&self) -> AppResult<usize>;
        fn daily_review_items(&self, q: &dr::DailyReviewFeedQuery) -> AppResult<(Vec<dr::DailyReviewFeedItem>, bool, Option<String>)>;
        fn save_daily_review_run(&self, r: &dr::DailyReviewRun, items: &[dr::DailyReviewFeedItem]) -> AppResult<()>;
        fn mark_daily_review_read(&self, id: Option<&str>, all: bool) -> AppResult<usize>;
    }
    fn daily_review_timezone(&self) -> AppResult<String> {
        Ok(Database::daily_history(
            self,
            &HistoryQuery {
                limit: Some(1),
                ..Default::default()
            },
        )?
        .timezone)
    }
    fn daily_review_context(
        &self,
        requested_day: Option<chrono::NaiveDate>,
        scope: dr::DailyReviewScope,
    ) -> AppResult<dr::DailyReviewUserContext> {
        use chrono::{Days, NaiveDate};
        let history = Database::daily_history(
            self,
            &HistoryQuery {
                limit: Some(14),
                ..Default::default()
            },
        )?;
        let today = NaiveDate::parse_from_str(&history.today, "%Y-%m-%d").unwrap_or_else(|_| {
            chrono::Utc::now()
                .with_timezone(&chrono_tz::Asia::Shanghai)
                .date_naive()
        });
        let rdate =
            requested_day.unwrap_or_else(|| today.checked_sub_days(Days::new(1)).unwrap_or(today));
        let rday = rdate.to_string();
        let target = history
            .records
            .iter()
            .find(|r| r.day == rday)
            .or_else(|| history.records.iter().find(|r| r.day <= rday))
            .or_else(|| history.records.first());
        let prev = target.and_then(|t| history.records.iter().find(|r| r.day < t.day));
        let portfolio = target.map(|rec| {
            let pt = prev
                .and_then(|p| (p.base_currency == rec.base_currency).then_some(p.total_assets))
                .flatten()
                .filter(|v| *v > 0.0);
            dr::DailyReviewPortfolioSummary {
                review_day: rec.day.clone(),
                base_currency: rec.base_currency.clone(),
                total_assets: rec.total_assets,
                net_assets: rec.net_assets,
                previous_day_change: rec.previous_day_change,
                previous_day_change_pct: rec
                    .previous_day_change
                    .zip(pt)
                    .map(|(d, p)| (d / p) * 100.0),
                carried: rec.carried,
                missing_fx: rec.missing_fx.clone(),
            }
        });
        let snapshot = Database::snapshot(self)?;
        let total_base = target
            .and_then(|r| r.total_assets)
            .filter(|v| *v > 0.0)
            .or_else(|| {
                (snapshot.valuation_status.comparable && snapshot.total_value > 0.0)
                    .then_some(snapshot.total_value)
            });
        let key_of = |sym: &str, id: &str| {
            if !sym.trim().is_empty() {
                sym.trim().to_ascii_uppercase()
            } else {
                format!("id:{id}")
            }
        };
        let mut by_key = std::collections::BTreeMap::<String, dr::ReviewTrackedAsset>::new();
        if let Some(rec) = target {
            for a in &rec.assets {
                if (a.holding.asset_class == "现金" && a.holding.market_value <= 0.0)
                    || (a.removed && a.change_kind != "removed")
                {
                    continue;
                }
                let prev_val = prev
                    .and_then(|p| {
                        p.assets
                            .iter()
                            .find(|x| x.holding.id == a.holding.id && !x.removed)
                    })
                    .and_then(|x| x.base_value)
                    .filter(|v| *v > 0.0);
                let weight = a.base_value.zip(total_base).map(|(v, t)| (v / t) * 100.0);
                let add = |dst: &mut Option<f64>, src: Option<f64>| {
                    if let (Some(x), Some(y)) = (*dst, src) {
                        *dst = Some(x + y);
                    }
                };
                by_key
                    .entry(key_of(&a.holding.symbol, &a.holding.id))
                    .and_modify(|e| {
                        e.in_portfolio = true;
                        add(&mut e.market_value, a.base_value);
                        add(&mut e.weight_pct, weight);
                        add(&mut e.day_change_amount, a.previous_day_change);
                    })
                    .or_insert_with(|| dr::ReviewTrackedAsset {
                        day_change_amount: a.previous_day_change,
                        day_change_pct: a
                            .previous_day_change
                            .zip(prev_val)
                            .map(|(d, p)| (d / p) * 100.0),
                        pct_point_change: a.pct_point_change,
                        ..tracked(
                            &a.holding,
                            a.base_value.or(Some(a.holding.market_value)),
                            weight,
                            &a.change_kind,
                        )
                    });
            }
        } else {
            for h in snapshot
                .holdings
                .iter()
                .filter(|h| h.market_value > 0.0 || h.quantity != Some(0.0))
            {
                by_key.entry(key_of(&h.symbol, &h.id)).or_insert_with(|| {
                    tracked(
                        h,
                        Some(h.market_value),
                        total_base.map(|t| (h.market_value / t) * 100.0),
                        "baseline",
                    )
                });
            }
        }
        let mut watch_signals = Vec::new();
        if matches!(scope, dr::DailyReviewScope::HoldingsAndWatch) {
            if let Ok(board) = Database::watch_board(self, rdate) {
                for row in board.rows {
                    let (symbol, name) = (row.entry.input.symbol, row.entry.input.name);
                    by_key
                        .entry(symbol.to_ascii_uppercase())
                        .and_modify(|e| e.in_watchlist = true)
                        .or_insert_with(|| dr::ReviewTrackedAsset {
                            symbol: symbol.clone(),
                            name: name.clone(),
                            asset_class: "股票".into(),
                            in_watchlist: true,
                            currency: "CNY".into(),
                            change_kind: "watch".into(),
                            valuation_date: row
                                .latest
                                .as_ref()
                                .map(|o| o.observed_on.clone())
                                .unwrap_or_default(),
                            ..Default::default()
                        });
                    if let Some(obs) = row.latest {
                        let st = match obs.status {
                            WatchStatus::Attention => "满足买点观察条件",
                            WatchStatus::Waiting => "观察等待中",
                            WatchStatus::Incomplete => "数据待补齐",
                        };
                        let y = obs
                            .yield_pct
                            .map_or_else(|| "股息率待定".into(), |v| format!("TTM股息率 {v:.2}%"));
                        let p = obs
                            .price
                            .map_or_else(String::new, |v| format!("收盘价 {v:.2}"));
                        watch_signals.push(dr::ReviewWatchSignal {
                            symbol,
                            name,
                            day: obs.observed_on,
                            alert: row.alert || matches!(obs.status, WatchStatus::Attention),
                            summary: format!("{st}（{p}，{y}）"),
                        });
                    }
                }
            }
        }
        let mut tracked_assets: Vec<_> = by_key.into_values().collect();
        tracked_assets.sort_by(|a, b| {
            b.in_portfolio
                .cmp(&a.in_portfolio)
                .then_with(|| {
                    b.weight_pct
                        .unwrap_or(0.0)
                        .total_cmp(&a.weight_pct.unwrap_or(0.0))
                })
                .then_with(|| a.symbol.cmp(&b.symbol))
        });
        Ok(dr::DailyReviewUserContext {
            timezone: history.timezone,
            today: history.today,
            review_day: rday,
            portfolio,
            tracked_assets,
            watch_signals,
            active_rules: vec![],
            methodology_prompt: Database::investment_methodology(self)?.prompt,
        })
    }
}
