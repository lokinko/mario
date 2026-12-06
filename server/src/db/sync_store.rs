use {
    crate::{
        db::{
            sync_format::{
                SyncDataset, SyncTable, SyncValue, SYNC_DATASET_SCHEMA_VERSION, SYNC_TABLES,
            },
            sync_validation::{
                quote_identifier, validate_synced_fx_provenance, validate_synced_holding_valuations,
            },
            Database,
        },
        storage::Value,
        AppError, AppResult,
    },
    chrono::Utc,
};

impl Database {
    pub fn export_sync_data(&self) -> AppResult<SyncDataset> {
        let conn = self.conn()?;
        let mut tables = Vec::with_capacity(SYNC_TABLES.len());
        for spec in SYNC_TABLES {
            let columns = spec
                .columns
                .iter()
                .map(|column| quote_identifier(column))
                .collect::<Vec<_>>();
            let sql = format!(
                "SELECT {} FROM {} {} ORDER BY {}",
                columns.join(","),
                quote_identifier(spec.name),
                if spec.name == "settings" {
                    format!("WHERE {}", super::settings::backup_predicate())
                } else {
                    String::new()
                },
                spec.order_by
            );
            let mut statement = conn.prepare(&sql)?;
            let rows = statement
                .query_map([], |row| {
                    let mut values = Vec::with_capacity(spec.columns.len());
                    for index in 0..spec.columns.len() {
                        values.push(match row.value(index)? {
                            Value::Null => SyncValue::Null,
                            Value::Integer(value) => SyncValue::Integer(*value),
                            Value::Real(value) => SyncValue::Real(*value),
                            Value::Text(value) => SyncValue::Text(value.clone()),
                            Value::TextArray(_) => SyncValue::Null,
                        });
                    }
                    Ok(values)
                })?
                .collect::<Result<Vec<_>, _>>()?;
            tables.push(SyncTable {
                name: spec.name.into(),
                columns: spec.columns.iter().copied().map(str::to_owned).collect(),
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
        let transaction = conn.transaction()?;
        transaction.execute_batch("SET CONSTRAINTS ALL DEFERRED")?;

        for spec in SYNC_TABLES.iter().rev() {
            let filter = if spec.name == "settings" {
                format!(" WHERE {}", super::settings::backup_predicate())
            } else {
                String::new()
            };
            transaction.execute(
                &format!("DELETE FROM {}{filter}", quote_identifier(spec.name)),
                [],
            )?;
        }
        for spec in SYNC_TABLES {
            let table = dataset
                .tables
                .iter()
                .find(|table| table.name == spec.name)
                .ok_or_else(|| AppError::Validation(format!("数据快照缺少 {}", spec.name)))?;
            let columns = spec
                .columns
                .iter()
                .map(|column| quote_identifier(column))
                .collect::<Vec<_>>();
            let placeholders = (1..=spec.columns.len())
                .map(|index| format!("${index}"))
                .collect::<Vec<_>>();
            let sql = format!(
                "INSERT INTO {} ({}) VALUES ({})",
                quote_identifier(spec.name),
                columns.join(","),
                placeholders.join(",")
            );
            let mut statement = transaction.prepare(&sql)?;
            for row in &table.rows {
                let values = row
                    .iter()
                    .map(|value| match value {
                        SyncValue::Null => Value::Null,
                        SyncValue::Integer(value) => Value::Integer(*value),
                        SyncValue::Real(value) => Value::Real(*value),
                        SyncValue::Text(value) => Value::Text(value.clone()),
                    })
                    .collect::<Vec<_>>();
                statement.execute(values)?;
            }
        }
        super::watch::validate(&transaction)?;
        super::options::validate(&transaction)?;
        super::daily::validate(&transaction)?;
        super::trades::validate_stored(&transaction)?;
        super::cash::initialize_balances(&transaction)?;
        super::amounts::initialize(&transaction)?;
        super::amounts::validate(&transaction)?;
        super::cash::validate(&transaction)?;
        super::corporate::validate(&transaction)?;
        super::memory::validate(&transaction)?;
        transaction.commit()?;
        Ok(())
    }
}
