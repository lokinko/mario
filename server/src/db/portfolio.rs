use {
    crate::{
        db::{
            snapshot::build_snapshot,
            validation::{
                normalized_holding_fx_provenance, validate_currency, validate_holding,
                validate_holding_valuation_evidence, validate_non_negative,
            },
            Database,
        },
        models::{
            market::quotes::SecurityPriceQuote,
            portfolio::{
                FinancialProfile, Holding, HoldingInput, HoldingValuationEvidence, Snapshot,
            },
        },
        storage::{params, OptionalRow},
        AppError, AppResult,
    },
    chrono::Utc,
    uuid::Uuid,
};

impl Database {
    pub fn snapshot(&self) -> AppResult<Snapshot> {
        let conn = self.conn()?;
        Self::snapshot_on(&conn)
    }

    pub fn trailing_dividends(
        &self,
        histories: &std::collections::BTreeMap<
            String,
            crate::models::market::dividends::DividendHistory,
        >,
        today: chrono::NaiveDate,
    ) -> AppResult<crate::models::accounting::DividendIncome> {
        Self::trailing_dividends_for_snapshot(&self.snapshot()?, histories, today)
    }

    pub fn trailing_dividends_for_snapshot(
        snapshot: &Snapshot,
        histories: &std::collections::BTreeMap<
            String,
            crate::models::market::dividends::DividendHistory,
        >,
        today: chrono::NaiveDate,
    ) -> AppResult<crate::models::accounting::DividendIncome> {
        super::amounts::trailing_dividends(snapshot, histories, today)
    }

    pub fn base_currency(&self) -> AppResult<String> {
        let profile: FinancialProfile = self
            .conn()?
            .query_row("SELECT payload FROM profile WHERE id = 1", [], |row| {
                row.get::<_, String>(0)
            })
            .optional()?
            .map(|value| serde_json::from_str(&value))
            .transpose()?
            .unwrap_or_default();
        Ok(profile.base_currency)
    }

    pub(super) fn snapshot_on(conn: &crate::storage::Connection) -> AppResult<Snapshot> {
        let profile_row = conn
            .query_row(
                "SELECT payload, updated_at FROM profile WHERE id = 1",
                [],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            )
            .optional()?;
        let (profile, profile_updated_at) = match profile_row {
            Some((payload, updated_at)) => (serde_json::from_str(&payload)?, Some(updated_at)),
            None => (FinancialProfile::default(), None),
        };

        let mut holding_stmt = conn.prepare("SELECT id, symbol, name, asset_class, market_value, cost_basis, target_pct, currency, fx_rate_to_base, valuation_date, fx_rate_source, fx_rate_observed_on, cost_price, quantity, current_price, CASE WHEN updated_at='' THEN created_at ELSE updated_at END FROM holdings ORDER BY created_at")?;
        let mut holding_revisions = std::collections::BTreeMap::new();
        let mut latest_updated_at = profile_updated_at;
        let holdings = holding_stmt
            .query_map([], |row| {
                let id: String = row.get(0)?;
                let revision: String = row.get(15)?;
                Ok((
                    Holding {
                        id,
                        symbol: row.get(1)?,
                        name: row.get(2)?,
                        asset_class: row.get(3)?,
                        market_value: row.get(4)?,
                        cost_basis: row.get(5)?,
                        cost_price: row.get(12)?,
                        quantity: row.get(13)?,
                        current_price: row.get(14)?,
                        target_pct: row.get(6)?,
                        currency: row.get(7)?,
                        fx_rate_to_base: row.get(8)?,
                        valuation_date: row.get(9)?,
                        fx_rate_source: row.get(10)?,
                        fx_rate_observed_on: row.get(11)?,
                    },
                    revision,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .map(|(holding, revision)| {
                if latest_updated_at
                    .as_deref()
                    .is_none_or(|current| revision.as_str() > current)
                {
                    latest_updated_at = Some(revision.clone());
                }
                holding_revisions.insert(holding.id.clone(), revision);
                holding
            })
            .collect::<Vec<_>>();
        let mut valuation_stmt = conn.prepare(
            "SELECT holding_id, symbol, quantity, unit_price, market_value, currency,
                    requested_on, observed_on, staleness_days, provider_code, provider_name,
                    exchange_name, mic_code, instrument_type, price_basis, source_url,
                    methodology_url, disclaimer, captured_at
             FROM holding_valuations ORDER BY holding_id",
        )?;
        let holding_valuations = valuation_stmt
            .query_map([], |row| {
                Ok(HoldingValuationEvidence {
                    holding_id: row.get(0)?,
                    symbol: row.get(1)?,
                    quantity: row.get(2)?,
                    unit_price: row.get(3)?,
                    market_value: row.get(4)?,
                    currency: row.get(5)?,
                    requested_on: row.get(6)?,
                    observed_on: row.get(7)?,
                    staleness_days: row.get(8)?,
                    provider_code: row.get(9)?,
                    provider_name: row.get(10)?,
                    exchange: row.get(11)?,
                    mic_code: row.get(12)?,
                    instrument_type: row.get(13)?,
                    price_basis: row.get(14)?,
                    source_url: row.get(15)?,
                    methodology_url: row.get(16)?,
                    disclaimer: row.get(17)?,
                    captured_at: row.get(18)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        drop(valuation_stmt);
        drop(holding_stmt);

        let updated_at = latest_updated_at.unwrap_or_else(|| Utc::now().to_rfc3339());
        let option_contracts = super::options::load(conn)?;
        let holding_trades = super::trades::load(conn)?;
        let cash_balances = super::cash::states(conn)?;
        let corporate_actions = super::corporate::load(conn)?;
        let holding_trade_summaries = super::trades::summaries_with_loaded(
            &holding_trades,
            &option_contracts,
            &corporate_actions,
        )?;
        let mut notices =
            conn.prepare("SELECT holding_id FROM trading_quarantine ORDER BY holding_id")?;
        let cleared_trade_holdings = notices
            .query_map([], |r| r.get(0))?
            .collect::<Result<Vec<_>, _>>()?;
        let data = super::snapshot::SnapshotData {
            profile,
            holdings,
            holding_valuations,
            updated_at,
            holding_revisions,
            option_contracts,
            holding_trades,
            cash_balances,
            holding_trade_summaries,
            corporate_actions,
            cleared_trade_holdings,
        };
        let accounting = super::amounts::build(conn, &data)?;
        let mut snapshot = build_snapshot(data, accounting)?;
        snapshot.stock_option_totals =
            super::options::totals(&snapshot, snapshot.accounting.as_ref().unwrap())?;
        Ok(snapshot)
    }

    pub fn save_profile(&self, profile: &FinancialProfile) -> AppResult<Snapshot> {
        let canonical = crate::models::accounting::normalize_profile(profile)?;
        let profile = &canonical;
        validate_non_negative(&[
            profile.monthly_income,
            profile.monthly_expense,
            profile.emergency_fund,
            profile.liabilities,
            profile.max_drawdown_pct,
        ])?;
        if !(0..=80).contains(&profile.horizon_years) {
            return Err(AppError::Validation("投资期限应在 0—80 年之间".into()));
        }
        validate_currency(&profile.base_currency)?;
        let mut normalized = profile.clone();
        normalized.base_currency = profile.base_currency.trim().to_ascii_uppercase();
        let payload = serde_json::to_string(&normalized)?;
        let mut conn = self.conn()?;
        let transaction = conn.transaction()?;
        let before = super::daily::prepare(&transaction)?;
        let previous_base_currency = before.profile.base_currency.clone();
        transaction.execute(
            "INSERT INTO profile (id, payload, updated_at) VALUES (1, $1, $2)
             ON CONFLICT(id) DO UPDATE SET payload=excluded.payload, updated_at=excluded.updated_at",
            params![payload, Utc::now().to_rfc3339()],
        )?;
        if !previous_base_currency.eq_ignore_ascii_case(&normalized.base_currency) {
            transaction.execute(
                "UPDATE holdings SET fx_rate_to_base=NULL, fx_rate_source='',
                    fx_rate_observed_on='', updated_at=$1",
                params![Utc::now().to_rfc3339()],
            )?;
        }
        super::fx::apply_holdings(&transaction)?;
        super::daily::finish(&transaction, &before, None)?;
        transaction.commit()?;
        drop(conn);
        self.snapshot()
    }

    pub fn add_holding(&self, input: &HoldingInput) -> AppResult<Snapshot> {
        if input.asset_class == "期权" {
            return Err(AppError::Validation(
                "请在标的股票中添加期权合约并记录开仓".into(),
            ));
        }
        let mut conn = self.conn()?;
        let transaction = conn.transaction()?;
        let before = super::daily::prepare(&transaction)?;
        let base_currency = before.profile.base_currency.clone();
        let mut input = super::fx::holding_input(&transaction, input, &base_currency)?;
        super::amounts::normalize(&mut input)?;
        super::cash::normalize_input(&mut input)?;
        super::cash::guard(&transaction, None, &input)?;
        normalize_holding_details(&mut input, false)?;
        let input = &input;
        validate_holding(input, &base_currency)?;
        let fx_rate_to_base = if input.currency.eq_ignore_ascii_case(&base_currency) {
            None
        } else {
            input.fx_rate_to_base
        };
        let (fx_rate_source, fx_rate_observed_on) = normalized_holding_fx_provenance(
            &input.currency,
            &base_currency,
            fx_rate_to_base,
            &input.fx_rate_source,
            &input.fx_rate_observed_on,
            &input.valuation_date,
        )?;
        let now = Utc::now().to_rfc3339();
        let id = Uuid::new_v4().to_string();
        transaction.execute(
            "INSERT INTO holdings (id, symbol, name, asset_class, market_value, cost_basis, target_pct, currency, fx_rate_to_base, valuation_date, fx_rate_source, fx_rate_observed_on, created_at, updated_at, cost_price, quantity, current_price)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $13, $14, $15, $16)",
            params![id, input.symbol.trim(), input.name.trim(), input.asset_class, input.market_value, input.cost_basis, input.target_pct, input.currency.trim().to_ascii_uppercase(), fx_rate_to_base, input.valuation_date.trim(), fx_rate_source, fx_rate_observed_on, now, input.cost_price, input.quantity, input.current_price],
        )?;
        if input.asset_class == "现金" {
            super::cash::confirm(
                &transaction,
                &id,
                &input.currency,
                crate::models::decimal::parse(
                    input
                        .cash_amount
                        .as_deref()
                        .unwrap_or(&input.market_value.to_string()),
                )?,
                &input.valuation_date,
            )?;
            super::financial::journal(
                &transaction,
                &id,
                "balance.open",
                &Option::<Holding>::None,
                input,
                input
                    .cash_amount
                    .as_deref()
                    .unwrap_or(&input.market_value.to_string()),
                ("建立存款核对基准", None),
            )?;
        }
        super::amounts::record_input(&transaction, &id, input, false)?;
        super::fx::apply_holdings(&transaction)?;
        super::daily::finish(&transaction, &before, None)?;
        transaction.commit()?;
        drop(conn);
        self.snapshot()
    }

    pub fn update_holding(&self, id: &str, input: &HoldingInput) -> AppResult<Snapshot> {
        let mut conn = self.conn()?;
        let transaction = conn.transaction()?;
        let before = super::daily::prepare(&transaction)?;
        let base_currency = before.profile.base_currency.clone();
        let mut input = super::fx::holding_input(&transaction, input, &base_currency)?;
        super::amounts::normalize(&mut input)?;
        if input.asset_class == "期权" || before.option_contracts.contains_key(id) {
            return Err(AppError::Validation(
                "期权数量与成本由成交管理，当前权利金请使用期权报价入口".into(),
            ));
        }
        if before
            .option_contracts
            .values()
            .any(|c| c.underlying_id == id)
        {
            let old = before.holdings.iter().find(|h| h.id == id).unwrap();
            if input.asset_class != old.asset_class
                || input.currency != old.currency
                || input.symbol.trim() != old.symbol
            {
                return Err(AppError::Validation(
                    "股票已有期权关联，不能更改其证券代码、类别或币种".into(),
                ));
            }
        }
        let trade_managed = super::trades::guard_edit(&transaction, id, &mut input)?;
        super::cash::normalize_input(&mut input)?;
        super::cash::guard(&transaction, Some(id), &input)?;
        normalize_holding_details(&mut input, trade_managed)?;
        let input = &input;
        validate_holding(input, &base_currency)?;
        let fx_rate_to_base = if input.currency.eq_ignore_ascii_case(&base_currency) {
            None
        } else {
            input.fx_rate_to_base
        };
        let (fx_rate_source, fx_rate_observed_on) = normalized_holding_fx_provenance(
            &input.currency,
            &base_currency,
            fx_rate_to_base,
            &input.fx_rate_source,
            &input.fx_rate_observed_on,
            &input.valuation_date,
        )?;
        let previous = transaction
            .query_row(
                "SELECT symbol, market_value, currency, valuation_date, quantity, current_price FROM holdings WHERE id=$1",
                [id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, f64>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, Option<f64>>(4)?,
                        row.get::<_, Option<f64>>(5)?,
                    ))
                },
            )
            .optional()?;
        let Some(previous) = previous else {
            return Err(AppError::Validation("找不到要更新的资产".into()));
        };
        let affected = transaction.execute(
            "UPDATE holdings SET symbol=$2, name=$3, asset_class=$4, market_value=$5, cost_basis=$6, target_pct=$7, currency=$8, fx_rate_to_base=$9, valuation_date=$10, fx_rate_source=$11, fx_rate_observed_on=$12, updated_at=$13, cost_price=$14, quantity=$15, current_price=$16 WHERE id=$1",
            params![id, input.symbol.trim(), input.name.trim(), input.asset_class, input.market_value, input.cost_basis, input.target_pct, input.currency.trim().to_ascii_uppercase(), fx_rate_to_base, input.valuation_date.trim(), fx_rate_source, fx_rate_observed_on, Utc::now().to_rfc3339(), input.cost_price, input.quantity, input.current_price],
        )?;
        if affected == 0 {
            return Err(AppError::Validation("找不到要更新的资产".into()));
        }
        let valuation_changed = previous.0 != input.symbol.trim()
            || (previous.1 - input.market_value).abs() > 0.005
            || !previous.2.eq_ignore_ascii_case(input.currency.trim())
            || previous.3 != input.valuation_date.trim()
            || previous.4 != input.quantity
            || previous.5 != input.current_price;
        if valuation_changed {
            transaction.execute("DELETE FROM holding_valuations WHERE holding_id=$1", [id])?;
        }
        if input.asset_class == "现金" {
            let next_amount = crate::models::decimal::parse(
                input
                    .cash_amount
                    .as_deref()
                    .unwrap_or(&input.market_value.to_string()),
            )?;
            super::cash::confirm(
                &transaction,
                id,
                &input.currency,
                next_amount,
                &input.valuation_date,
            )?;
            let cash_delta = if previous.2.eq_ignore_ascii_case(&input.currency) {
                (next_amount
                    - crate::models::decimal::parse(
                        &before
                            .cash_balances
                            .iter()
                            .find(|b| b.holding_id == id)
                            .map_or_else(|| previous.1.to_string(), |b| b.amount.clone()),
                    )?)
                .normalize()
                .to_string()
            } else {
                "0".into()
            };
            super::financial::journal(
                &transaction,
                id,
                "balance.confirm",
                &serde_json::json!({"holding":before.holdings.iter().find(|h| h.id == id),"cashBalance":before.cash_balances.iter().find(|b|b.holding_id==id)}),
                input,
                &cash_delta,
                ("重新核对实际存款", None),
            )?;
        }
        super::amounts::record_input(&transaction, id, input, trade_managed)?;
        super::fx::apply_holdings(&transaction)?;
        super::daily::finish(&transaction, &before, None)?;
        transaction.commit()?;
        drop(conn);
        self.snapshot()
    }

    pub fn apply_verified_holding_valuation(
        &self,
        id: &str,
        quantity: f64,
        quote: &SecurityPriceQuote,
    ) -> AppResult<Snapshot> {
        if super::options::get(&*self.conn()?, id)?.is_some() {
            return Err(AppError::Validation(
                "期权须录入合约权利金，不能采用股票行情".into(),
            ));
        }
        validate_holding_valuation_evidence(quantity, quote)?;
        if self.register_corporate_actions(id, quote)? {
            return Err(AppError::Validation(
                "存在待确认公司行动，请先核对数量与成本调整".into(),
            ));
        }
        let market_value = quantity * quote.close;
        if !market_value.is_finite() || market_value <= 0.0 || market_value > 1e15 {
            return Err(AppError::Validation("数量乘以单位价格后的市值无效".into()));
        }
        let captured_at = Utc::now().to_rfc3339();
        let mut conn = self.conn()?;
        let transaction = conn.transaction()?;
        let before = super::daily::prepare(&transaction)?;
        let holding_currency = transaction
            .query_row("SELECT currency FROM holdings WHERE id=$1", [id], |row| {
                row.get::<_, String>(0)
            })
            .optional()?
            .ok_or_else(|| AppError::Validation("找不到要估值的资产".into()))?;
        if !holding_currency.eq_ignore_ascii_case(&quote.currency) {
            return Err(AppError::Validation(format!(
                "行情以 {} 计价，但持仓币种是 {}；请先核对代码和币种",
                quote.currency, holding_currency
            )));
        }
        let holding = before
            .holdings
            .iter()
            .find(|holding| holding.id == id)
            .ok_or_else(|| AppError::Validation("找不到要估值的资产".into()))?;
        if before.holding_trades.iter().any(|t| t.holding_id == id)
            && (holding.quantity != Some(quantity) || holding.symbol != quote.symbol.trim())
        {
            return Err(AppError::Validation(
                "交易持仓的数量和证券代码不能通过估值修改".into(),
            ));
        }
        validate_detail_totals(
            holding.cost_price,
            Some(quantity),
            Some(quote.close),
            market_value,
            holding
                .cost_price
                .map_or(holding.cost_basis, |cost| cost * quantity),
        )?;
        transaction.execute(
            "UPDATE holdings
             SET symbol=$2, market_value=$3, valuation_date=$4,
                 fx_rate_to_base=CASE WHEN valuation_date=$4 THEN fx_rate_to_base ELSE NULL END,
                 fx_rate_source=CASE WHEN valuation_date=$4 THEN fx_rate_source ELSE '' END,
                 fx_rate_observed_on=CASE WHEN valuation_date=$4 THEN fx_rate_observed_on ELSE '' END,
                 updated_at=$5, quantity=$6, current_price=$7,
                 cost_basis=CASE WHEN cost_price IS NOT NULL THEN cost_price * $6 ELSE cost_basis END
             WHERE id=$1",
            params![id, quote.symbol.trim(), market_value, quote.requested_on, captured_at, quantity, quote.close],
        )?;
        transaction.execute(
            "INSERT INTO holding_valuations (
               holding_id, symbol, quantity, unit_price, market_value, currency,
               requested_on, observed_on, staleness_days, provider_code, provider_name,
               exchange_name, mic_code, instrument_type, price_basis, source_url,
               methodology_url, disclaimer, captured_at
             ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19)
             ON CONFLICT(holding_id) DO UPDATE SET
               symbol=excluded.symbol, quantity=excluded.quantity,
               unit_price=excluded.unit_price, market_value=excluded.market_value,
               currency=excluded.currency, requested_on=excluded.requested_on,
               observed_on=excluded.observed_on, staleness_days=excluded.staleness_days,
               provider_code=excluded.provider_code, provider_name=excluded.provider_name,
               exchange_name=excluded.exchange_name, mic_code=excluded.mic_code,
               instrument_type=excluded.instrument_type, price_basis=excluded.price_basis,
               source_url=excluded.source_url, methodology_url=excluded.methodology_url,
               disclaimer=excluded.disclaimer, captured_at=excluded.captured_at",
            params![
                id,
                quote.symbol.trim(),
                quantity,
                quote.close,
                market_value,
                quote.currency.trim().to_ascii_uppercase(),
                quote.requested_on,
                quote.observed_on,
                quote.staleness_days,
                quote.provider_code,
                quote.provider_name,
                quote.exchange,
                quote.mic_code,
                quote.instrument_type,
                quote.price_basis,
                quote.source_url,
                quote.methodology_url,
                quote.disclaimer,
                captured_at,
            ],
        )?;
        super::amounts::apply_quote(&transaction, id, quantity, quote)?;
        super::fx::apply_holdings(&transaction)?;
        super::daily::finish(&transaction, &before, None)?;
        transaction.commit()?;
        drop(conn);
        self.snapshot()
    }

    pub fn delete_holding(
        &self,
        id: &str,
        input: &crate::models::portfolio::HoldingDeleteInput,
    ) -> AppResult<Snapshot> {
        let mut conn = self.conn()?;
        let transaction = conn.transaction()?;
        let operation = super::financial::operation("holding.delete", id, input)?;
        if let Some(snapshot) = super::financial::replay(&transaction, &operation)? {
            return Ok(snapshot);
        }
        let before = super::daily::prepare(&transaction)?;
        let Some(holding) = before.holdings.iter().find(|h| h.id == id) else {
            return Err(AppError::Validation("找不到要删除的资产".into()));
        };
        if before
            .option_contracts
            .values()
            .any(|c| c.underlying_id == id)
        {
            return Err(AppError::Validation(
                "请先移除关联期权合约，再删除标的股票；真实平仓请记录成交".into(),
            ));
        }
        if before.cleared_trade_holdings.iter().any(|h| h == id) {
            return Err(AppError::Validation(
                "存在隔离交易链，请先修复原始记录".into(),
            ));
        }
        let trades: Vec<_> = before
            .holding_trades
            .iter()
            .filter(|t| t.holding_id == id)
            .collect();
        if (!trades.is_empty() || !input.expected_revision.is_empty())
            && before.holding_revisions.get(id) != Some(&input.expected_revision)
        {
            return Err(AppError::Conflict(
                "持仓已更新，请刷新并核对后重新删除".into(),
            ));
        }
        let cash_delta = if !trades.is_empty() {
            "0".into()
        } else {
            before
                .cash_balances
                .iter()
                .find(|b| b.holding_id == id)
                .map(|b| {
                    crate::models::decimal::parse(&b.amount).map(|n| (-n).normalize().to_string())
                })
                .transpose()?
                .unwrap_or_else(|| "0".into())
        };
        super::financial::journal(
            &transaction,
            id,
            "holding.delete",
            &serde_json::json!({"holding":holding,"option":before.option_contracts.get(id),"trades":trades,"accounting":before.accounting.as_ref().and_then(|a|a.holdings.get(id)),"cashBalance":before.cash_balances.iter().find(|b|b.holding_id==id),"corporateActions":before.corporate_actions.iter().filter(|a|a.holding_id==id).collect::<Vec<_>>()}),
            &Option::<Holding>::None,
            &cash_delta,
            ("用户删除持仓及关联交易", Some(&operation.0)),
        )?;
        transaction.execute("DELETE FROM holding_trades WHERE holding_id=$1", [id])?;
        transaction.execute("DELETE FROM holdings WHERE id=$1", [id])?;
        transaction.execute("DELETE FROM cash_state WHERE holding_id=$1", [id])?;
        transaction.execute("DELETE FROM corporate_actions WHERE holding_id=$1", [id])?;
        super::fx::apply_holdings(&transaction)?;
        super::daily::finish(&transaction, &before, None)?;
        let snapshot = super::financial::complete(&transaction, &operation)?;
        transaction.commit()?;
        Ok(snapshot)
    }
}

fn normalize_holding_details(input: &mut HoldingInput, trade_managed: bool) -> AppResult<()> {
    validate_non_negative(
        &input
            .cost_price
            .into_iter()
            .chain(input.quantity)
            .chain(input.current_price)
            .collect::<Vec<_>>(),
    )?;
    if input
        .cost_price
        .into_iter()
        .chain(input.quantity)
        .chain(input.current_price)
        .any(|value| value > 1e15)
    {
        return Err(AppError::Validation(
            "成本价、持仓数和当前价格超过允许范围".into(),
        ));
    }
    if input.quantity.is_some() != input.current_price.is_some() {
        return Err(AppError::Validation("持仓数和当前价格需一起填写".into()));
    }
    if input.cost_price.is_some() && input.quantity.is_none() {
        return Err(AppError::Validation(
            "填写成本价时请补充持仓数和当前价格".into(),
        ));
    }
    if let (Some(quantity), Some(price)) = (input.quantity, input.current_price) {
        input.market_value = quantity * price;
        if !trade_managed {
            if let Some(cost) = input.cost_price {
                input.cost_basis = quantity * cost;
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
    if input.cost_basis > 1e15 {
        return Err(AppError::Validation("持仓总成本超过允许范围".into()));
    }
    Ok(())
}

pub(super) fn validate_detail_totals(
    cost_price: Option<f64>,
    quantity: Option<f64>,
    current_price: Option<f64>,
    market_value: f64,
    cost_basis: f64,
) -> AppResult<()> {
    let values = cost_price.into_iter().chain(quantity).chain(current_price);
    if values
        .clone()
        .any(|value| !value.is_finite() || !(0.0..=1e15).contains(&value))
        || quantity.is_some() != current_price.is_some()
        || (cost_price.is_some() && quantity.is_none())
    {
        return Err(AppError::Validation("持仓数量和价格无效或不完整".into()));
    }
    if let (Some(quantity), Some(price)) = (quantity, current_price) {
        let matches = |actual: f64, expected: f64| {
            actual.is_finite()
                && expected.is_finite()
                && expected <= 1e15
                && (actual - expected).abs() <= 0.005_f64.max(expected.abs() * 1e-10)
        };
        if !matches(market_value, quantity * price)
            || cost_price.is_some_and(|cost| !matches(cost_basis, quantity * cost))
        {
            return Err(AppError::Validation("持仓总金额与数量、价格不一致".into()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod edge_tests {
    use super::*;

    #[test]
    fn base_currency_defaults_when_profile_missing_and_snapshot_tracks_latest_revision() {
        let db = Database::test();
        assert_eq!(db.base_currency().unwrap(), "CNY");

        let profile = FinancialProfile {
            base_currency: "usd".into(),
            ..FinancialProfile::default()
        };
        db.save_profile(&profile).unwrap();
        assert_eq!(db.base_currency().unwrap(), "USD");

        let holding: HoldingInput = serde_json::from_value(serde_json::json!({
            "name": "测试债券",
            "symbol": "",
            "assetClass": "债券",
            "marketValue": 5000,
            "costBasis": 5000,
            "targetPct": 0,
            "currency": "USD",
            "valuationDate": "2026-01-02"
        }))
        .unwrap();
        let added = db.add_holding(&holding).unwrap();
        let id = added.holdings[0].id.clone();

        // Simulate a legacy holding row with empty updated_at; snapshot must fall back to created_at.
        db.conn()
            .unwrap()
            .execute(
                "UPDATE holdings SET created_at = '2099-01-02T03:04:05Z', updated_at = '' WHERE id = $1",
                [id.as_str()],
            )
            .unwrap();
        let snap = db.snapshot().unwrap();
        assert_eq!(
            snap.holding_revisions.get(&id).map(String::as_str),
            Some("2099-01-02T03:04:05Z")
        );
        assert_eq!(snap.updated_at, "2099-01-02T03:04:05Z");
    }
}
