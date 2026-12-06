use crate::error::{AppError, AppResult};
use serde::{Deserialize, Serialize};
en! { #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)] pub enum SyncValue { Null, Integer(i64), Real(f64), Text(String), } }
st! {
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)] #[serde(rename_all = "camelCase")] pub struct SyncTable { pub name: String, pub columns: Vec<String>, pub rows: Vec<Vec<SyncValue>> }
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)] #[serde(rename_all = "camelCase")] pub struct SyncDataset { pub schema_version: u32, pub exported_at: String, pub tables: Vec<SyncTable> }
    #[derive(Clone, Copy)] pub(super) struct SyncTableSpec { pub(super) name: &'static str, pub(super) columns: &'static str, pub(super) order_by: &'static str }
}
impl SyncTableSpec {
    pub(super) fn cols(&self) -> Vec<&'static str> {
        self.columns.split(',').collect()
    }
}
const fn spec(name: &'static str, columns: &'static str, order_by: &'static str) -> SyncTableSpec {
    SyncTableSpec {
        name,
        columns,
        order_by,
    }
}
pub(super) const SYNC_TABLES: &[SyncTableSpec] = &[
    spec("profile", "id,payload,updated_at", "id"),
    spec("holdings", "id,symbol,name,asset_class,market_value,cost_basis,target_pct,currency,fx_rate_to_base,valuation_date,fx_rate_source,fx_rate_observed_on,created_at,updated_at,cost_price,quantity,current_price", "id"),
    spec("analyses", "id,question,answer,audit,trace,created_at", "id"),
    spec("research_evidence", "id,asset_name,title,publisher,source_url,source_tier,evidence_type,stance,as_of_date,claim,notes,active,captured_at,category", "id"),
    spec("holding_valuations", "holding_id,symbol,quantity,unit_price,market_value,currency,requested_on,observed_on,staleness_days,provider_code,provider_name,exchange_name,mic_code,instrument_type,price_basis,source_url,methodology_url,disclaimer,captured_at", "holding_id"),
    spec("daily_settings", "id,timezone", "id"),
    spec("daily_entries", "id,day,entity_id,payload", "day, entity_id"),
    spec("settings", "key,value", "key"),
    spec("research_attachments", "id,evidence_id,name,byte_size,data_base64,extracted_text,extraction_note", "id"),
    spec("holding_trades", "id,holding_id,payload,created_at", "created_at, id"),
    spec("financial_operations", "id,request_hash,payload,created_at", "created_at,id"),
    spec("financial_journal", "id,holding_id,kind,before_payload,after_payload,cash_delta,reason,created_at,operation_id", "created_at,id"),
    spec("trading_quarantine", "holding_id,payload,reason,created_at", "holding_id"),
    spec("cash_state", "currency,holding_id,amount,baseline_id,confirmed_on,confirmed_at,needs_reconciliation", "currency, holding_id"),
    spec("corporate_actions", "id,holding_id,payload", "id"),
    spec("holding_options", "holding_id,underlying_id,payload", "holding_id"),
    spec("holding_amounts", "holding_id,payload", "holding_id"),
    spec("watch_entries", "symbol,payload,checked_at,checked_for,refresh_failed", "symbol"),
    spec("watch_observations", "symbol,day,payload,alert,read_at", "symbol,day"),
    spec("watch_dividends", "symbol,payload", "symbol"),
    spec("analysis_memories", "id,kind,origin,statement,rationale,source_analysis_ids,quote,active,created_at,updated_at", "id"),
    spec("daily_review_runs", "id,review_day,trigger,status,payload,created_at", "review_day, created_at, id"),
    spec("daily_review_items", "id,run_id,review_day,kind,symbol,importance,payload,read_at,created_at", "review_day, created_at, id"),
];
pub const SYNC_DATASET_SCHEMA_VERSION: u32 = 34;
impl SyncDataset {
    pub fn validate(&self) -> AppResult<()> {
        if self.schema_version != SYNC_DATASET_SCHEMA_VERSION {
            return Err(AppError::Validation(format!(
                "不支持的数据快照版本 {}，当前仅支持 v{}",
                self.schema_version, SYNC_DATASET_SCHEMA_VERSION
            )));
        }
        chrono::DateTime::parse_from_rfc3339(&self.exported_at)
            .map_err(|_| AppError::Validation("数据快照时间格式无效".into()))?;
        reject!(
            self.tables.len() != SYNC_TABLES.len(),
            "数据快照缺少必要数据表"
        );
        let mut total_rows = 0_usize;
        for s in SYNC_TABLES {
            let table = self
                .tables
                .iter()
                .find(|t| t.name == s.name)
                .ok_or_else(|| AppError::Validation(format!("数据快照缺少 {}", s.name)))?;
            let cols = s.cols();
            if table.columns.len() != cols.len()
                || table.columns.iter().zip(&cols).any(|(a, b)| a != b)
            {
                return Err(AppError::Validation(format!(
                    "数据表 {} 的字段结构不匹配",
                    s.name
                )));
            }
            total_rows += table.rows.len();
            reject!(total_rows > 50_000, "同步记录超过 50000 条安全上限");
            for row in &table.rows {
                if row.len() != cols.len() {
                    return Err(AppError::Validation(format!(
                        "数据表 {} 存在字段数量错误的记录",
                        s.name
                    )));
                }
                for (index, value) in row.iter().enumerate() {
                    let limit = if s.name == "research_attachments" && index == 4 {
                        crate::attachments::MAX_BYTES.div_ceil(3) * 4
                    } else {
                        2 * 1024 * 1024
                    };
                    match value {
                        SyncValue::Real(n) if !n.is_finite() => {
                            return Err(AppError::Validation("同步数据包含无效数字".into()));
                        }
                        SyncValue::Text(t) if t.len() > limit => {
                            return Err(AppError::Validation("同步字段超过大小上限".into()));
                        }
                        _ => {}
                    }
                }
            }
        }
        super::sync_validation::validate_synced_settings(self)?;
        super::fx::validate_sync(self)?;
        super::sync_validation::validate_synced_attachments(self)
    }
}
