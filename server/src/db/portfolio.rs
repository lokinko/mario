use crate::db::validation::{
    normalized_holding_fx_provenance, validate_currency, validate_holding,
    validate_holding_valuation_evidence, validate_non_negative,
};
use crate::db::{snapshot::build_snapshot, Database};
use crate::models::market::quotes::SecurityPriceQuote;
use crate::models::portfolio as pm;
use crate::storage::{params, Connection, OptionalRow, Transaction};
use crate::{AppError as E, AppResult as R};
use chrono::Utc;
use std::collections::{BTreeMap, HashMap};
use std::sync::{OnceLock, PoisonError, RwLock};
use uuid::Uuid;
type SnapshotCacheKey = (String, String, String, i64);
fn snapshot_cache() -> &'static RwLock<HashMap<SnapshotCacheKey, pm::Snapshot>> {
    static CACHE: OnceLock<RwLock<HashMap<SnapshotCacheKey, pm::Snapshot>>> = OnceLock::new();
    CACHE.get_or_init(|| RwLock::new(HashMap::new()))
}
fn de_pairs<V: serde::de::DeserializeOwned, C: FromIterator<(String, V)>>(raw: &str) -> R<C> {
    serde_json::from_str::<Vec<(String, String)>>(raw)?
        .into_iter()
        .map(|(k, p)| Ok((k, serde_json::from_str(&p)?)))
        .collect()
}
fn de_list<V: serde::de::DeserializeOwned>(raw: &str) -> R<Vec<V>> {
    serde_json::from_str::<Vec<String>>(raw)?
        .iter()
        .map(|s| Ok(serde_json::from_str(s)?))
        .collect()
}
impl Database {
    pub fn snapshot(&self) -> R<pm::Snapshot> {
        Self::snapshot_on(&*self.conn()?)
    }
    pub fn trailing_dividends(
        &self,
        histories: &BTreeMap<String, crate::models::market::dividends::DividendHistory>,
        today: chrono::NaiveDate,
    ) -> R<crate::models::accounting::DividendIncome> {
        Self::trailing_dividends_for_snapshot(&self.snapshot()?, histories, today)
    }
    pub fn trailing_dividends_for_snapshot(
        snapshot: &pm::Snapshot,
        histories: &BTreeMap<String, crate::models::market::dividends::DividendHistory>,
        today: chrono::NaiveDate,
    ) -> R<crate::models::accounting::DividendIncome> {
        super::amounts::trailing_dividends(snapshot, histories, today)
    }
    pub fn base_currency(&self) -> R<String> {
        Ok(self
            .conn()?
            .query_json_opt::<pm::FinancialProfile>("SELECT payload FROM profile WHERE id = 1", [])?
            .unwrap_or_default()
            .base_currency)
    }
    fn write_snapshot(
        &self,
        body: impl FnOnce(&Transaction<'_>, &pm::Snapshot) -> R<()>,
    ) -> R<pm::Snapshot> {
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        let before = super::daily::prepare(&tx)?;
        body(&tx, &before)?;
        super::fx::apply_holdings(&tx)?;
        super::daily::finish(&tx, &before, None)?;
        tx.commit()?;
        drop(conn);
        self.snapshot()
    }
    pub(super) fn snapshot_on(conn: &Connection) -> R<pm::Snapshot> {
        let cache_key = if !conn.in_transaction() {
            conn.query_row(
                "SELECT current_database()::text, current_schema()::text, revision FROM data_revision WHERE id = 1",
                [], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, crate::models::market::today(), r.get::<_, i64>(2)?)),
            ).optional()?
        } else {
            None
        };
        if let Some(cached) = cache_key.as_ref().and_then(|k| {
            snapshot_cache()
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .get(k)
                .cloned()
        }) {
            return Ok(cached);
        }
        let raw = conn.query_row(
            "SELECT (SELECT payload FROM profile WHERE id = 1), (SELECT updated_at FROM profile WHERE id = 1), \
             COALESCE((SELECT json_agg(json_build_array(json_build_object('id',id,'symbol',symbol,'name',name,'assetClass',asset_class,'marketValue',market_value,'costBasis',cost_basis,'targetPct',target_pct,'currency',currency,'fxRateToBase',fx_rate_to_base,'valuationDate',valuation_date,'fxRateSource',fx_rate_source,'fxRateObservedOn',fx_rate_observed_on,'costPrice',cost_price,'quantity',quantity,'currentPrice',current_price), CASE WHEN updated_at='' THEN created_at ELSE updated_at END) ORDER BY created_at)::text FROM holdings), '[]'), \
             COALESCE((SELECT json_agg(json_build_object('holdingId',holding_id,'symbol',symbol,'quantity',quantity,'unitPrice',unit_price,'marketValue',market_value,'currency',currency,'requestedOn',requested_on,'observedOn',observed_on,'stalenessDays',staleness_days,'providerCode',provider_code,'providerName',provider_name,'exchange',exchange_name,'micCode',mic_code,'instrumentType',instrument_type,'priceBasis',price_basis,'sourceUrl',source_url,'methodologyUrl',methodology_url,'disclaimer',disclaimer,'capturedAt',captured_at) ORDER BY holding_id)::text FROM holding_valuations), '[]'), \
             COALESCE((SELECT json_agg(json_build_array(holding_id, payload) ORDER BY holding_id)::text FROM holding_options), '[]'), \
             COALESCE((SELECT json_agg(payload ORDER BY created_at, id)::text FROM holding_trades WHERE holding_id NOT IN (SELECT holding_id FROM trading_quarantine)), '[]'), \
             COALESCE((SELECT json_agg(json_build_object('currency',currency,'holdingId',holding_id,'amount',amount,'baselineId',baseline_id,'confirmedOn',confirmed_on,'confirmedAt',confirmed_at,'needsReconciliation',needs_reconciliation<>0) ORDER BY currency, holding_id)::text FROM cash_state), '[]'), \
             COALESCE((SELECT json_agg(payload ORDER BY id)::text FROM corporate_actions), '[]'), \
             COALESCE((SELECT json_agg(holding_id ORDER BY holding_id)::text FROM trading_quarantine), '[]'), \
             COALESCE((SELECT json_agg(json_build_array(holding_id, payload))::text FROM holding_amounts), '[]')",
            [], |r| Ok((r.get::<_, Option<String>>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?, r.get::<_, String>(5)?, r.get::<_, String>(6)?, r.get::<_, String>(7)?, r.get::<_, String>(8)?, r.get::<_, String>(9)?)),
        )?;
        let (profile, mut latest_updated_at) = match (raw.0, raw.1) {
            (Some(p), Some(u)) => (serde_json::from_str(&p)?, Some(u)),
            _ => (pm::FinancialProfile::default(), None),
        };
        let mut holding_revisions = BTreeMap::new();
        let holdings = serde_json::from_str::<Vec<(pm::Holding, String)>>(&raw.2)?
            .into_iter()
            .map(|(h, rev)| {
                if latest_updated_at
                    .as_deref()
                    .is_none_or(|c| rev.as_str() > c)
                {
                    latest_updated_at = Some(rev.clone());
                }
                holding_revisions.insert(h.id.clone(), rev);
                h
            })
            .collect();
        let (option_contracts, holding_trades, corporate_actions, stored_amounts) = (
            de_pairs(&raw.4)?,
            de_list(&raw.5)?,
            de_list(&raw.7)?,
            de_pairs(&raw.9)?,
        );
        let has_updated_at = latest_updated_at.is_some();
        let holding_trade_summaries = super::trades::summaries_with_loaded(
            &holding_trades,
            &option_contracts,
            &corporate_actions,
        )?;
        let data = super::snapshot::SnapshotData {
            profile,
            holdings,
            holding_valuations: serde_json::from_str(&raw.3)?,
            updated_at: latest_updated_at.unwrap_or_else(|| Utc::now().to_rfc3339()),
            holding_revisions,
            option_contracts,
            holding_trades,
            cash_balances: serde_json::from_str(&raw.6)?,
            holding_trade_summaries,
            corporate_actions,
            cleared_trade_holdings: serde_json::from_str(&raw.8)?,
        };
        let accounting = super::amounts::build_with_loaded(conn, &data, stored_amounts)?;
        let mut snapshot = build_snapshot(data, accounting)?;
        snapshot.stock_option_totals =
            super::options::totals(&snapshot, snapshot.accounting.as_ref().unwrap())?;
        if has_updated_at {
            if let Some(key) = cache_key {
                let mut cache = snapshot_cache()
                    .write()
                    .unwrap_or_else(PoisonError::into_inner);
                if cache.len() >= 128 {
                    cache.clear();
                }
                cache.retain(|k, _| k.0 != key.0 || k.1 != key.1);
                cache.insert(key, snapshot.clone());
            }
        }
        Ok(snapshot)
    }
    pub fn save_profile(&self, profile: &pm::FinancialProfile) -> R<pm::Snapshot> {
        let mut n = crate::models::accounting::normalize_profile(profile)?;
        validate_non_negative(&[
            n.monthly_income,
            n.monthly_expense,
            n.emergency_fund,
            n.liabilities,
            n.max_drawdown_pct,
        ])?;
        reject!(
            !(0..=80).contains(&n.horizon_years),
            "投资期限应在 0—80 年之间"
        );
        validate_currency(&n.base_currency)?;
        n.base_currency = n.base_currency.trim().to_ascii_uppercase();
        let (payload, now) = (serde_json::to_string(&n)?, Utc::now().to_rfc3339());
        self.write_snapshot(|tx, before| {
            tx.execute("INSERT INTO profile (id, payload, updated_at) VALUES (1, $1, $2) ON CONFLICT(id) DO UPDATE SET payload=excluded.payload, updated_at=excluded.updated_at", params![payload, now])?;
            if !before.profile.base_currency.eq_ignore_ascii_case(&n.base_currency) {
                tx.execute("UPDATE holdings SET fx_rate_to_base=NULL, fx_rate_source='', fx_rate_observed_on='', updated_at=$1", params![now])?;
            }
            Ok(())
        })
    }
    pub fn add_holding(&self, input: &pm::HoldingInput) -> R<pm::Snapshot> {
        reject!(
            input.asset_class == "期权",
            "请在标的股票中添加期权合约并记录开仓"
        );
        self.write_snapshot(|tx, before| {
            let mut input = super::fx::holding_input(tx, input, &before.profile.base_currency)?;
            super::amounts::normalize(&mut input)?;
            let (input, fx_rate, fx_src, fx_obs) = finalize_holding_input(tx, None, input, &before.profile.base_currency, false)?;
            let (now, id) = (Utc::now().to_rfc3339(), Uuid::new_v4().to_string());
            tx.execute(
                "INSERT INTO holdings (id, symbol, name, asset_class, market_value, cost_basis, target_pct, currency, fx_rate_to_base, valuation_date, fx_rate_source, fx_rate_observed_on, created_at, updated_at, cost_price, quantity, current_price) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$13,$14,$15,$16)",
                params![id, input.symbol.trim(), input.name.trim(), input.asset_class, input.market_value, input.cost_basis, input.target_pct, input.currency.trim().to_ascii_uppercase(), fx_rate, input.valuation_date.trim(), fx_src, fx_obs, now, input.cost_price, input.quantity, input.current_price],
            )?;
            if input.asset_class == "现金" {
                let cash_str = input.cash_amount.as_deref().map_or_else(|| input.market_value.to_string(), str::to_owned);
                super::cash::confirm(tx, &id, &input.currency, crate::models::decimal::parse(&cash_str)?, &input.valuation_date)?;
                super::financial::journal(tx, &id, "balance.open", &Option::<pm::Holding>::None, &input, &cash_str, ("建立存款核对基准", None))?;
            }
            super::amounts::record_input(tx, &id, &input, false)
        })
    }
    pub fn update_holding(&self, id: &str, input: &pm::HoldingInput) -> R<pm::Snapshot> {
        self.write_snapshot(|tx, before| {
            let base = &before.profile.base_currency;
            let mut input = super::fx::holding_input(tx, input, base)?;
            super::amounts::normalize(&mut input)?;
            reject!(input.asset_class == "期权" || before.option_contracts.contains_key(id), "期权数量与成本由成交管理，当前权利金请使用期权报价入口");
            if before.option_contracts.values().any(|c| c.underlying_id == id) {
                let old = before.holdings.iter().find(|h| h.id == id).unwrap();
                reject!(input.asset_class != old.asset_class || input.currency != old.currency || input.symbol.trim() != old.symbol, "股票已有期权关联，不能更改其证券代码、类别或币种");
            }
            let trade_managed = super::trades::guard_edit(tx, id, &mut input)?;
            let (input, fx_rate, fx_src, fx_obs) = finalize_holding_input(tx, Some(id), input, base, trade_managed)?;
            let prev = tx.query_opt("SELECT symbol, market_value, currency, valuation_date, quantity, current_price FROM holdings WHERE id=$1", [id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, Option<f64>>(4)?, r.get::<_, Option<f64>>(5)?))
            })?.ok_or_else(|| E::Validation("找不到要更新的资产".into()))?;
            let affected = tx.execute(
                "UPDATE holdings SET symbol=$2, name=$3, asset_class=$4, market_value=$5, cost_basis=$6, target_pct=$7, currency=$8, fx_rate_to_base=$9, valuation_date=$10, fx_rate_source=$11, fx_rate_observed_on=$12, updated_at=$13, cost_price=$14, quantity=$15, current_price=$16 WHERE id=$1",
                params![id, input.symbol.trim(), input.name.trim(), input.asset_class, input.market_value, input.cost_basis, input.target_pct, input.currency.trim().to_ascii_uppercase(), fx_rate, input.valuation_date.trim(), fx_src, fx_obs, Utc::now().to_rfc3339(), input.cost_price, input.quantity, input.current_price],
            )?;
            reject!(affected == 0, "找不到要更新的资产");
            if prev.0 != input.symbol.trim() || (prev.1 - input.market_value).abs() > 0.005 || !prev.2.eq_ignore_ascii_case(input.currency.trim()) || prev.3 != input.valuation_date.trim() || prev.4 != input.quantity || prev.5 != input.current_price {
                tx.execute("DELETE FROM holding_valuations WHERE holding_id=$1", [id])?;
            }
            if input.asset_class == "现金" {
                let next_amount = crate::models::decimal::parse(input.cash_amount.as_deref().unwrap_or(&input.market_value.to_string()))?;
                super::cash::confirm(tx, id, &input.currency, next_amount, &input.valuation_date)?;
                let cash_delta = if prev.2.eq_ignore_ascii_case(&input.currency) {
                    let prev_amt = before.cash_balances.iter().find(|b| b.holding_id == id).map_or_else(|| prev.1.to_string(), |b| b.amount.clone());
                    (next_amount - crate::models::decimal::parse(&prev_amt)?).normalize().to_string()
                } else { "0".into() };
                super::financial::journal(tx, id, "balance.confirm", &serde_json::json!({"holding": before.holdings.iter().find(|h| h.id == id), "cashBalance": before.cash_balances.iter().find(|b| b.holding_id == id)}), &input, &cash_delta, ("重新核对实际存款", None))?;
            }
            super::amounts::record_input(tx, id, &input, trade_managed)
        })
    }
    pub fn apply_verified_holding_valuation(
        &self,
        id: &str,
        quantity: f64,
        quote: &SecurityPriceQuote,
    ) -> R<pm::Snapshot> {
        reject!(
            super::options::get(&*self.conn()?, id)?.is_some(),
            "期权须录入合约权利金，不能采用股票行情"
        );
        validate_holding_valuation_evidence(quantity, quote)?;
        reject!(
            self.register_corporate_actions(id, quote)?,
            "存在待确认公司行动，请先核对数量与成本调整"
        );
        let (mv, captured_at) = (quantity * quote.close, Utc::now().to_rfc3339());
        reject!(
            !mv.is_finite() || mv <= 0.0 || mv > 1e15,
            "数量乘以单位价格后的市值无效"
        );
        self.write_snapshot(|tx, before| {
            let holding = before.holdings.iter().find(|h| h.id == id).ok_or_else(|| E::Validation("找不到要估值的资产".into()))?;
            reject!(!holding.currency.eq_ignore_ascii_case(&quote.currency), format!("行情以 {} 计价，但持仓币种是 {}；请先核对代码和币种", quote.currency, holding.currency));
            reject!(before.holding_trades.iter().any(|t| t.holding_id == id) && (holding.quantity != Some(quantity) || holding.symbol != quote.symbol.trim()), "交易持仓的数量和证券代码不能通过估值修改");
            validate_detail_totals(holding.cost_price, Some(quantity), Some(quote.close), mv, holding.cost_price.map_or(holding.cost_basis, |c| c * quantity))?;
            tx.execute(
                "UPDATE holdings SET symbol=$2, market_value=$3, valuation_date=$4, fx_rate_to_base=CASE WHEN valuation_date=$4 THEN fx_rate_to_base ELSE NULL END, fx_rate_source=CASE WHEN valuation_date=$4 THEN fx_rate_source ELSE '' END, fx_rate_observed_on=CASE WHEN valuation_date=$4 THEN fx_rate_observed_on ELSE '' END, updated_at=$5, quantity=$6, current_price=$7, cost_basis=CASE WHEN cost_price IS NOT NULL THEN cost_price * $6 ELSE cost_basis END WHERE id=$1",
                params![id, quote.symbol.trim(), mv, quote.requested_on, captured_at, quantity, quote.close],
            )?;
            tx.execute(
                "INSERT INTO holding_valuations (holding_id, symbol, quantity, unit_price, market_value, currency, requested_on, observed_on, staleness_days, provider_code, provider_name, exchange_name, mic_code, instrument_type, price_basis, source_url, methodology_url, disclaimer, captured_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19) ON CONFLICT(holding_id) DO UPDATE SET symbol=excluded.symbol, quantity=excluded.quantity, unit_price=excluded.unit_price, market_value=excluded.market_value, currency=excluded.currency, requested_on=excluded.requested_on, observed_on=excluded.observed_on, staleness_days=excluded.staleness_days, provider_code=excluded.provider_code, provider_name=excluded.provider_name, exchange_name=excluded.exchange_name, mic_code=excluded.mic_code, instrument_type=excluded.instrument_type, price_basis=excluded.price_basis, source_url=excluded.source_url, methodology_url=excluded.methodology_url, disclaimer=excluded.disclaimer, captured_at=excluded.captured_at",
                params![id, quote.symbol.trim(), quantity, quote.close, mv, quote.currency.trim().to_ascii_uppercase(), quote.requested_on, quote.observed_on, quote.staleness_days, quote.provider_code, quote.provider_name, quote.exchange, quote.mic_code, quote.instrument_type, quote.price_basis, quote.source_url, quote.methodology_url, quote.disclaimer, captured_at],
            )?;
            super::amounts::apply_quote(tx, id, quantity, quote)
        })
    }
    pub fn delete_holding(&self, id: &str, input: &pm::HoldingDeleteInput) -> R<pm::Snapshot> {
        super::financial::run_op(self, "holding.delete", id, input, |tx, before, op_id| {
            let holding = before
                .holdings
                .iter()
                .find(|h| h.id == id)
                .ok_or_else(|| E::Validation("找不到要删除的资产".into()))?;
            reject!(
                before
                    .option_contracts
                    .values()
                    .any(|c| c.underlying_id == id),
                "请先移除关联期权合约，再删除标的股票；真实平仓请记录成交"
            );
            reject!(
                before.cleared_trade_holdings.iter().any(|h| h == id),
                "存在隔离交易链，请先修复原始记录"
            );
            let trades: Vec<_> = before
                .holding_trades
                .iter()
                .filter(|t| t.holding_id == id)
                .collect();
            reject!(
                (!trades.is_empty() || !input.expected_revision.is_empty())
                    && before.holding_revisions.get(id) != Some(&input.expected_revision),
                Conflict,
                "持仓已更新，请刷新并核对后重新删除"
            );
            let cash_delta = if !trades.is_empty() {
                "0".into()
            } else {
                before
                    .cash_balances
                    .iter()
                    .find(|b| b.holding_id == id)
                    .map(|b| {
                        crate::models::decimal::parse(&b.amount)
                            .map(|n| (-n).normalize().to_string())
                    })
                    .transpose()?
                    .unwrap_or_else(|| "0".into())
            };
            super::financial::journal(
                tx,
                id,
                "holding.delete",
                &serde_json::json!({"holding":holding,"option":before.option_contracts.get(id),"trades":trades,"accounting":before.accounting.as_ref().and_then(|a|a.holdings.get(id)),"cashBalance":before.cash_balances.iter().find(|b|b.holding_id==id),"corporateActions":before.corporate_actions.iter().filter(|a|a.holding_id==id).collect::<Vec<_>>()}),
                &Option::<pm::Holding>::None,
                &cash_delta,
                ("用户删除持仓及关联交易", Some(op_id)),
            )?;
            for sql in [
                "DELETE FROM holding_trades WHERE holding_id=$1",
                "DELETE FROM holdings WHERE id=$1",
                "DELETE FROM cash_state WHERE holding_id=$1",
                "DELETE FROM corporate_actions WHERE holding_id=$1",
            ] {
                tx.execute(sql, [id])?;
            }
            super::fx::apply_holdings(tx)?;
            Ok(true)
        })
    }
}
fn finalize_holding_input(
    tx: &Connection,
    id: Option<&str>,
    mut input: pm::HoldingInput,
    base: &str,
    managed: bool,
) -> R<(pm::HoldingInput, Option<f64>, String, String)> {
    super::cash::normalize_input(&mut input)?;
    super::cash::guard(tx, id, &input)?;
    let vals: Vec<f64> = input
        .cost_price
        .into_iter()
        .chain(input.quantity)
        .chain(input.current_price)
        .collect();
    validate_non_negative(&vals)?;
    reject!(
        vals.iter().any(|&v| v > 1e15),
        "成本价、持仓数和当前价格超过允许范围"
    );
    reject!(
        input.quantity.is_some() != input.current_price.is_some(),
        "持仓数和当前价格需一起填写"
    );
    reject!(
        input.cost_price.is_some() && input.quantity.is_none(),
        "填写成本价时请补充持仓数和当前价格"
    );
    if let (Some(q), Some(p)) = (input.quantity, input.current_price) {
        input.market_value = q * p;
        if !managed {
            if let Some(c) = input.cost_price {
                input.cost_basis = q * c;
            }
        }
    }
    validate_detail_totals(
        input.cost_price,
        input.quantity,
        input.current_price,
        input.market_value,
        input.cost_basis,
    )?;
    reject!(input.cost_basis > 1e15, "持仓总成本超过允许范围");
    validate_holding(&input, base)?;
    let fx_rate = (!input.currency.eq_ignore_ascii_case(base))
        .then_some(input.fx_rate_to_base)
        .flatten();
    let (fx_src, fx_obs) = normalized_holding_fx_provenance(
        &input.currency,
        base,
        fx_rate,
        &input.fx_rate_source,
        &input.fx_rate_observed_on,
        &input.valuation_date,
    )?;
    Ok((input, fx_rate, fx_src, fx_obs))
}
pub(super) fn validate_detail_totals(
    cp: Option<f64>,
    qty: Option<f64>,
    cur: Option<f64>,
    mv: f64,
    cb: f64,
) -> R<()> {
    let vals = cp.into_iter().chain(qty).chain(cur);
    reject!(
        vals.clone()
            .any(|v| !v.is_finite() || !(0.0..=1e15).contains(&v))
            || qty.is_some() != cur.is_some()
            || (cp.is_some() && qty.is_none()),
        "持仓数量和价格无效或不完整"
    );
    if let (Some(q), Some(p)) = (qty, cur) {
        let ok = |a: f64, e: f64| {
            a.is_finite()
                && e.is_finite()
                && e <= 1e15
                && (a - e).abs() <= 0.005_f64.max(e.abs() * 1e-10)
        };
        reject!(
            !ok(mv, q * p) || cp.is_some_and(|c| !ok(cb, q * c)),
            "持仓总金额与数量、价格不一致"
        );
    }
    Ok(())
}
