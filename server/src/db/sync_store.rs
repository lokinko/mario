use crate::db::sync_format::SYNC_TABLES;
use crate::db::sync_format::{SyncDataset, SyncTable, SyncValue, SYNC_DATASET_SCHEMA_VERSION};
use crate::db::sync_validation::validate_synced_holding_valuations;
use crate::db::sync_validation::{quote_identifier, validate_synced_fx_provenance};
use crate::{db::Database, storage::Value, AppError, AppResult};
use chrono::Utc;
impl Database {
    pub fn export_sync_data(&self) -> AppResult<SyncDataset> {
        let conn = self.conn()?;
        let mut tables = Vec::with_capacity(SYNC_TABLES.len());
        for spec in SYNC_TABLES {
            let cols = spec.cols();
            let quoted: Vec<_> = cols.iter().map(|c| quote_identifier(c)).collect();
            let filter = if spec.name == "settings" {
                format!("WHERE {}", super::settings::backup_predicate())
            } else {
                String::new()
            };
            let sql = format!(
                "SELECT {} FROM {} {filter} ORDER BY {}",
                quoted.join(","),
                quote_identifier(spec.name),
                spec.order_by
            );
            let rows = conn.query_all(&sql, [], |row| {
                (0..cols.len())
                    .map(|i| {
                        Ok(match row.value(i)? {
                            Value::Null => SyncValue::Null,
                            Value::Integer(v) => SyncValue::Integer(*v),
                            Value::Real(v) => SyncValue::Real(*v),
                            Value::Text(v) => SyncValue::Text(v.clone()),
                            Value::TextArray(_) => SyncValue::Null,
                        })
                    })
                    .collect()
            })?;
            tables.push(SyncTable {
                name: spec.name.into(),
                columns: cols.into_iter().map(str::to_owned).collect(),
                rows,
            });
        }
        let dataset = SyncDataset {
            schema_version: SYNC_DATASET_SCHEMA_VERSION,
            exported_at: Utc::now().to_rfc3339(),
            tables,
        };
        dataset.validate()?;
        Ok(dataset)
    }
    pub fn import_sync_data(&self, dataset: &SyncDataset) -> AppResult<()> {
        dataset.validate()?;
        validate_synced_fx_provenance(dataset)?;
        validate_synced_holding_valuations(dataset)?;
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        tx.execute_batch("SET CONSTRAINTS ALL DEFERRED")?;
        for spec in SYNC_TABLES.iter().rev() {
            let filter = if spec.name == "settings" {
                format!(" WHERE {}", super::settings::backup_predicate())
            } else {
                String::new()
            };
            tx.execute(
                &format!("DELETE FROM {}{filter}", quote_identifier(spec.name)),
                [],
            )?;
        }
        for spec in SYNC_TABLES {
            let table = dataset
                .tables
                .iter()
                .find(|t| t.name == spec.name)
                .ok_or_else(|| AppError::Validation(format!("数据快照缺少 {}", spec.name)))?;
            let cols = spec.cols();
            let quoted: Vec<_> = cols.iter().map(|c| quote_identifier(c)).collect();
            let ph: Vec<_> = (1..=cols.len()).map(|i| format!("${i}")).collect();
            let sql = format!(
                "INSERT INTO {} ({}) VALUES ({})",
                quote_identifier(spec.name),
                quoted.join(","),
                ph.join(",")
            );
            for row in &table.rows {
                let values: Vec<_> = row
                    .iter()
                    .map(|v| match v {
                        SyncValue::Null => Value::Null,
                        SyncValue::Integer(x) => Value::Integer(*x),
                        SyncValue::Real(x) => Value::Real(*x),
                        SyncValue::Text(x) => Value::Text(x.clone()),
                    })
                    .collect();
                tx.execute(&sql, values)?;
            }
        }
        super::watch::validate(&tx)?;
        super::options::validate(&tx)?;
        super::daily::validate(&tx)?;
        super::trades::validate_stored(&tx)?;
        super::cash::initialize_balances(&tx)?;
        super::amounts::initialize(&tx)?;
        super::amounts::validate(&tx)?;
        super::cash::validate(&tx)?;
        super::corporate::validate(&tx)?;
        super::memory::validate(&tx)?;
        tx.commit()?;
        Ok(())
    }
}
