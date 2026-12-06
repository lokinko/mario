use crate::db::sync_format::{SyncDataset, SyncTable, SyncValue};
use crate::db::validation::{normalized_fx_provenance, validate_holding_valuation_evidence};
use crate::models::{market::quotes::SecurityPriceQuote, portfolio::FinancialProfile};
use crate::{AppError, AppResult as R};
use std::collections::{HashMap, HashSet};
pub(super) fn quote_identifier(v: &str) -> String {
    format!("\"{}\"", v.replace('"', "\"\""))
}
fn sync_text<'a>(row: &'a [SyncValue], i: usize, label: &str) -> R<&'a str> {
    match row.get(i) {
        Some(SyncValue::Text(v)) => Ok(v),
        _ => Err(AppError::Validation(format!("同步{label}字段类型无效"))),
    }
}
fn sync_opt_real(row: &[SyncValue], i: usize, label: &str) -> R<Option<f64>> {
    match row.get(i) {
        Some(SyncValue::Null) => Ok(None),
        Some(SyncValue::Real(v)) => Ok(Some(*v)),
        _ => Err(AppError::Validation(format!("同步{label}字段类型无效"))),
    }
}
fn sync_real(row: &[SyncValue], i: usize, label: &str) -> R<f64> {
    match row.get(i) {
        Some(SyncValue::Real(v)) => Ok(*v),
        Some(SyncValue::Integer(v)) => Ok(*v as f64),
        _ => Err(AppError::Validation(format!("同步{label}字段类型无效"))),
    }
}
fn find_table<'a>(ds: &'a SyncDataset, name: &str, msg: &str) -> R<&'a SyncTable> {
    ds.tables
        .iter()
        .find(|t| t.name == name)
        .ok_or_else(|| AppError::Validation(msg.into()))
}
fn validate_synced_fx_row(row: &[SyncValue], base: &str) -> R<()> {
    let (ccy, rate, src, obs, eff_on) = (
        sync_text(row, 7, "币种")?,
        sync_opt_real(row, 8, "汇率")?,
        sync_text(row, 10, "汇率来源")?,
        sync_text(row, 11, "汇率观察日")?,
        sync_text(row, 9, "估值日期")?,
    );
    reject!(
        ccy.eq_ignore_ascii_case(base) && rate.is_some(),
        "同步数据中的同币种记录不能携带折算汇率"
    );
    let eff = if matches!(src, "central_daily" | "central_manual") {
        obs
    } else {
        eff_on
    };
    let canon = normalized_fx_provenance(ccy, base, rate, src, obs, eff)?;
    reject!(canon.0 != src || canon.1 != obs, "同步汇率来源不是规范形式");
    Ok(())
}
pub(super) fn validate_synced_fx_provenance(ds: &SyncDataset) -> R<()> {
    if ds.schema_version < 6 {
        return Ok(());
    }
    let profile = match find_table(ds, "profile", "数据快照缺少 profile")?
        .rows
        .first()
    {
        Some(r) => serde_json::from_str::<FinancialProfile>(sync_text(r, 1, "财务档案")?)
            .map_err(|_| AppError::Validation("同步财务档案格式无效".into()))?,
        None => FinancialProfile::default(),
    };
    for row in &find_table(ds, "holdings", "数据快照缺少 holdings")?.rows {
        if !sync_text(row, 7, "持仓币种")?.eq_ignore_ascii_case(&profile.base_currency)
            && matches!(row.get(8), Some(SyncValue::Null))
            && sync_text(row, 10, "汇率来源")?.is_empty()
            && sync_text(row, 11, "汇率日期")?.is_empty()
        {
            continue;
        }
        validate_synced_fx_row(row, &profile.base_currency)?;
    }
    Ok(())
}
pub(super) fn validate_synced_holding_valuations(ds: &SyncDataset) -> R<()> {
    if ds.schema_version < 9 {
        return Ok(());
    }
    let holdings = find_table(ds, "holdings", "数据快照缺少 holdings")?;
    if ds.schema_version >= 14 {
        for r in &holdings.rows {
            if sync_text(r, 3, "资产类别")? != "期权" {
                super::portfolio::validate_detail_totals(
                    sync_opt_real(r, 14, "成本价")?,
                    sync_opt_real(r, 15, "持仓数")?,
                    sync_opt_real(r, 16, "当前价格")?,
                    sync_real(r, 4, "市值")?,
                    sync_real(r, 5, "总成本")?,
                )?;
            }
        }
    }
    let by_id = holdings
        .rows
        .iter()
        .map(|r| Ok((sync_text(r, 0, "持仓 ID")?, r)))
        .collect::<R<HashMap<_, _>>>()?;
    let mut seen = HashSet::new();
    for row in &find_table(ds, "holding_valuations", "数据快照缺少 holding_valuations")?.rows
    {
        let hid = sync_text(row, 0, "估值持仓 ID")?;
        reject!(!seen.insert(hid), "同步数据包含重复持仓估值");
        let (qty, mv, stale) = (
            sync_real(row, 2, "持仓数量")?,
            sync_real(row, 4, "持仓估值")?,
            sync_real(row, 8, "价格回退天数")?,
        );
        reject!(stale.fract() != 0.0, "同步价格回退天数无效");
        let quote = SecurityPriceQuote {
            exact_close: None,
            splits: Vec::new(),
            symbol: sync_text(row, 1, "行情代码")?.into(),
            currency: sync_text(row, 5, "行情币种")?.into(),
            close: sync_real(row, 3, "单位价格")?,
            requested_on: sync_text(row, 6, "请求日期")?.into(),
            observed_on: sync_text(row, 7, "观察日期")?.into(),
            staleness_days: stale as i64,
            provider_code: sync_text(row, 9, "价格来源代码")?.into(),
            provider_name: sync_text(row, 10, "价格来源名称")?.into(),
            exchange: sync_text(row, 11, "交易所")?.into(),
            mic_code: sync_text(row, 12, "MIC")?.into(),
            instrument_type: sync_text(row, 13, "证券类型")?.into(),
            price_basis: sync_text(row, 14, "价格口径")?.into(),
            source_url: sync_text(row, 15, "价格来源地址")?.into(),
            methodology_url: sync_text(row, 16, "价格方法地址")?.into(),
            disclaimer: sync_text(row, 17, "价格限制")?.into(),
        };
        validate_holding_valuation_evidence(qty, &quote)?;
        let expected = qty * quote.close;
        reject!(
            (mv - expected).abs() > 0.005_f64.max(expected.abs() * 1e-10),
            "同步持仓估值与数量、单位价格不一致"
        );
        chrono::DateTime::parse_from_rfc3339(sync_text(row, 18, "行情采集时间")?)
            .map_err(|_| AppError::Validation("同步行情采集时间无效".into()))?;
        let h = by_id
            .get(hid)
            .ok_or_else(|| AppError::Validation("同步持仓估值找不到对应持仓".into()))?;
        reject!(
            sync_text(h, 1, "持仓代码")? != quote.symbol
                || !sync_text(h, 7, "持仓币种")?.eq_ignore_ascii_case(&quote.currency)
                || sync_text(h, 9, "持仓估值日")? != quote.requested_on
                || (sync_real(h, 4, "持仓市值")? - mv).abs() > 0.005,
            "同步持仓与价格估值证据不一致"
        );
    }
    Ok(())
}
pub(super) fn validate_synced_attachments(ds: &SyncDataset) -> R<()> {
    use crate::attachments::{decode, MAX_BYTES, MAX_FILES, MAX_TEXT_CHARS};
    use crate::models::research::ResearchAttachmentInput;
    let Some(table) = ds.tables.iter().find(|t| t.name == "research_attachments") else {
        return Ok(());
    };
    let ids: HashSet<_> = find_table(ds, "research_evidence", "快照缺少资料表")?
        .rows
        .iter()
        .filter_map(|r| match &r[0] {
            SyncValue::Text(id) => Some(id.as_str()),
            _ => None,
        })
        .collect();
    let (mut seen, mut totals) = (HashSet::new(), HashMap::<String, (usize, usize)>::new());
    for row in &table.rows {
        let s = |i| sync_text(row, i, "附件快照");
        let (id, parent) = (s(0)?, s(1)?);
        reject!(
            uuid::Uuid::parse_str(id).is_err() || !seen.insert(id) || !ids.contains(parent),
            "附件快照的资料关联无效"
        );
        let bytes = decode(&ResearchAttachmentInput {
            name: s(2)?.into(),
            data_base64: s(4)?.into(),
        })?;
        reject!(
            row[3] != SyncValue::Integer(bytes.len() as i64)
                || s(5)?.chars().count() > MAX_TEXT_CHARS
                || s(6)?.chars().count() > 500,
            "附件快照内容无效"
        );
        let t = totals.entry(parent.into()).or_default();
        (t.0, t.1) = (t.0 + 1, t.1 + bytes.len());
        reject!(
            t.0 > MAX_FILES || t.1 > MAX_BYTES,
            "附件快照超过数量或大小限制"
        );
    }
    Ok(())
}
pub(super) fn validate_synced_settings(ds: &SyncDataset) -> R<()> {
    use super::settings::{ai::AiSetting, is_backup_setting, user::UserSetting};
    let Some(table) = ds.tables.iter().find(|t| t.name == "settings") else {
        return Ok(());
    };
    for row in &table.rows {
        let (k, v) = (sync_text(row, 0, "设置键")?, sync_text(row, 1, "设置值")?);
        reject!(!is_backup_setting(k), "数据快照包含不支持的设置项");
        if k == UserSetting::Methodology.key() {
            crate::models::methodology::InvestmentMethodologyInput { prompt: v.into() }
                .validate()?;
        } else if k == UserSetting::WatchRules.key() {
            serde_json::from_str::<crate::models::watch::rules::WatchRules>(v)?.validate()?;
        } else if k == AiSetting::DreamState.key() {
            serde_json::from_str::<crate::models::memory::DreamState>(v)?.validate()?;
        } else if k == AiSetting::DailyReviewSettings.key() {
            serde_json::from_str::<crate::models::daily_review::DailyReviewSettings>(v)?
                .validate()?;
        }
    }
    Ok(())
}
