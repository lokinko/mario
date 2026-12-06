use crate::models::market::quotes::SecurityPriceQuote;
use crate::models::portfolio::HoldingInput;
use crate::models::research::{ResearchEvidenceInput, ResearchEvidenceTagsInput};
use crate::{AppError, AppResult as R};
use chrono::{Local, NaiveDate, Utc};
fn parse_day(s: &str, msg: &str) -> R<NaiveDate> {
    NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d").map_err(|_| AppError::Validation(msg.into()))
}
fn shanghai_today() -> NaiveDate {
    Utc::now()
        .with_timezone(&chrono_tz::Asia::Shanghai)
        .date_naive()
}
pub(super) fn validate_non_negative(values: &[f64]) -> R<()> {
    reject!(
        values.iter().any(|v| !v.is_finite() || *v < 0.0),
        "金额、比例和期限必须是有效的非负数"
    );
    Ok(())
}
pub(super) fn validate_currency(value: &str) -> R<()> {
    let c = value.trim();
    reject!(
        c.len() != 3 || !c.bytes().all(|b| b.is_ascii_alphabetic()),
        "币种必须使用三个英文字母，例如 CNY、USD 或 HKD"
    );
    Ok(())
}
pub(super) fn normalized_fx_provenance(
    ccy: &str,
    base: &str,
    rate: Option<f64>,
    src: &str,
    obs_on: &str,
    eff_on: &str,
) -> R<(String, String)> {
    if ccy.trim().eq_ignore_ascii_case(base.trim()) {
        return Ok((String::new(), String::new()));
    }
    reject!(
        rate.is_none_or(|r| !r.is_finite() || r <= 0.0 || r > 1e9),
        "外币折算汇率必须是有效正数"
    );
    let src = if src.trim().is_empty() {
        "user_declared"
    } else {
        src.trim()
    };
    reject!(src.chars().count() > 120, "汇率来源不能超过 120 个字符");
    let eff = parse_day(eff_on, "估值日期必须使用 YYYY-MM-DD")?;
    let obs_str = if obs_on.trim().is_empty() {
        eff_on.trim()
    } else {
        obs_on.trim()
    };
    let obs = parse_day(obs_str, "汇率观察日期必须使用 YYYY-MM-DD")?;
    reject!(obs > eff, "汇率观察日期不能晚于对应的估值日期");
    reject!(obs > shanghai_today(), "汇率观察日期不能晚于今天");
    Ok((src.into(), obs_str.into()))
}
pub(super) fn normalized_holding_fx_provenance(
    ccy: &str,
    base: &str,
    rate: Option<f64>,
    src: &str,
    obs: &str,
    eff: &str,
) -> R<(String, String)> {
    if !ccy.eq_ignore_ascii_case(base)
        && rate.is_none()
        && src.trim().is_empty()
        && obs.trim().is_empty()
    {
        return Ok((String::new(), String::new()));
    }
    let e = if matches!(src, "central_daily" | "central_manual") {
        obs
    } else {
        eff
    };
    normalized_fx_provenance(ccy, base, rate, src, obs, e)
}
pub(super) fn validate_holding(i: &HoldingInput, base: &str) -> R<()> {
    reject!(
        i.name.trim().is_empty() || i.market_value < 0.0 || i.market_value > 1e15,
        "资产名称和有效的非负市值为必填项"
    );
    validate_non_negative(&[i.market_value, i.cost_basis, i.target_pct])?;
    reject!(
        !i.target_pct.is_finite() || !(0.0..=100.0).contains(&i.target_pct),
        "目标权重必须在 0—100% 之间"
    );
    validate_currency(&i.currency)?;
    reject!(
        parse_day(&i.valuation_date, "持仓估值日期必须使用 YYYY-MM-DD")?
            > Local::now().date_naive(),
        "持仓估值日期不能晚于今天"
    );
    reject!(
        i.currency.eq_ignore_ascii_case(base)
            && i.fx_rate_to_base
                .is_some_and(|r| !r.is_finite() || r <= 0.0),
        "汇率必须是有效正数"
    );
    normalized_holding_fx_provenance(
        &i.currency,
        base,
        i.fx_rate_to_base,
        &i.fx_rate_source,
        &i.fx_rate_observed_on,
        &i.valuation_date,
    )?;
    Ok(())
}
pub(super) fn validate_holding_valuation_evidence(qty: f64, q: &SecurityPriceQuote) -> R<()> {
    if let Some(exact) = &q.exact_close {
        use rust_decimal::{prelude::ToPrimitive, Decimal};
        let p = Decimal::from_str_exact(exact)
            .map_err(|_| AppError::Validation("行情原始价格无效".into()))?;
        reject!(
            p <= Decimal::ZERO
                || p > Decimal::from(1_000_000_000_000_000_i64)
                || !p
                    .to_f64()
                    .is_some_and(|v| (v - q.close).abs() <= 4.0 * f64::EPSILON * v.abs().max(1.0)),
            "行情价格与精确原值不一致"
        );
    }
    reject!(
        !qty.is_finite() || qty <= 0.0 || qty > 1e15,
        "持仓数量必须是有效正数"
    );
    reject!(
        !q.close.is_finite() || q.close <= 0.0 || q.close > 1e15,
        "证券单位价格必须是有效正数"
    );
    let req = parse_day(&q.requested_on, "证券价格请求日期无效")?;
    let obs = parse_day(&q.observed_on, "证券价格观察日期无效")?;
    reject!(
        req > shanghai_today()
            || obs > req
            || (req - obs).num_days() != q.staleness_days
            || !(0..=1830).contains(&q.staleness_days),
        "证券价格日期或回退天数不一致"
    );
    validate_currency(&q.currency)?;
    let u = reqwest::Url::parse(&q.source_url)
        .map_err(|_| AppError::Validation("证券价格来源地址无效".into()))?;
    let canon = crate::models::market::canonical_symbol(&q.symbol).ok();
    let https = u.scheme() == "https" && u.username().is_empty() && u.password().is_none();
    let twelve = https
        && u.host_str() == Some("api.twelvedata.com")
        && u.path() == "/time_series"
        && u.query_pairs()
            .find(|(k, _)| k == "symbol")
            .is_some_and(|(_, v)| v == q.symbol.as_str())
        && !u
            .query_pairs()
            .any(|(k, _)| k.eq_ignore_ascii_case("apikey"));
    let yahoo = https
        && matches!(
            u.host_str(),
            Some("query1.finance.yahoo.com" | "query2.finance.yahoo.com")
        )
        && canon
            .as_deref()
            .is_some_and(|s| u.path() == format!("/v8/finance/chart/{s}"))
        && u.query_pairs().any(|(k, v)| k == "interval" && v == "1d");
    let em = canon
        .as_deref()
        .and_then(|s| crate::models::market::eastmoney::security(s, &q.exchange))
        .is_some_and(|sec| {
            sec.currency == q.currency
                && sec.matches_url(&u, q.price_basis == "forward_adjusted_daily_close")
        });
    let pair = (q.provider_code.as_str(), q.price_basis.as_str());
    let supported = (em
        && q.provider_name == "东方财富"
        && matches!(
            pair,
            ("eastmoney_daily_close", "unadjusted_daily_close")
                | ("eastmoney_forward_close", "forward_adjusted_daily_close")
        )
        && canon.as_deref().is_some_and(|s| {
            q.methodology_url == crate::models::market::eastmoney_methodology_url(s)
        }))
        || (twelve
            && q.provider_code == "twelve_data_raw_close"
            && q.provider_name == "Twelve Data"
            && q.price_basis == "unadjusted_daily_close"
            && q.methodology_url == "https://twelvedata.com/docs/market-data/time-series")
        || (yahoo
            && q.provider_name == "Yahoo Finance"
            && matches!(
                pair,
                ("yahoo_daily_close", "split_adjusted_daily_close")
                    | ("yahoo_forward_close", "forward_adjusted_daily_close")
            )
            && q.methodology_url == crate::models::market::METHODOLOGY_URL);
    reject!(
        q.symbol.trim().is_empty()
            || q.symbol.chars().count() > 80
            || !supported
            || q.disclaimer.trim().is_empty()
            || q.exchange.chars().count() > 120
            || q.mic_code.chars().count() > 32
            || q.instrument_type.chars().count() > 120,
        "证券价格来源或元数据不是受支持的规范形式"
    );
    Ok(())
}
pub(super) fn validate_research_evidence(input: &ResearchEvidenceInput) -> R<()> {
    crate::attachments::validate(&input.attachments)?;
    reject!(
        input.content.trim().is_empty() && input.attachments.is_empty(),
        "请填写原始资料内容"
    );
    reject!(
        input.content.chars().count() > 20_000,
        "原始资料不能超过 20000 个字符"
    );
    Ok(())
}
pub(super) fn research_evidence_tags(asset: &str, cat: &str) -> R<ResearchEvidenceTagsInput> {
    let tags = ResearchEvidenceTagsInput {
        asset_name: asset.trim().to_owned(),
        category: cat.trim().to_owned(),
    };
    reject!(
        tags.asset_name.chars().count() > 80 || tags.asset_name.contains(char::is_control),
        "关联股票需在 80 个字符以内且为单行"
    );
    reject!(
        tags.category.chars().count() > 20 || tags.category.contains(char::is_control),
        "信息类型需在 20 个字符以内且为单行"
    );
    Ok(tags)
}
