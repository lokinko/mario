//! External v1/v2 watchlist exports are converted once, then use the normal atomic restore.
use crate::db::sync_format::{
    SyncDataset, SyncTable, SyncValue, SYNC_DATASET_SCHEMA_VERSION, SYNC_TABLES,
};
use crate::db::Database;
use crate::models::accounting::HoldingAmounts;
use crate::models::market::{is_a_share_stock, is_mainland_fund};
use crate::models::portfolio::{HoldingTrade, TradeKind};
use crate::models::watch::WatchInput;
use crate::{AppError as E, AppResult as R};
use chrono::{DateTime, Utc};
use rust_decimal::{prelude::ToPrimitive, Decimal};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;
dto! {
    struct Export { version: String, exported_at: String, selected_account_id: Option<String>, data: Data }
    struct Data { accounts: Option<Vec<Account>>, watchlist: Option<Vec<Stock>> }
    struct Account { id: String, name: String, watchlist: Vec<Stock>, fee_config: Option<Value>, cash_tracking_enabled: Option<bool>, cash_balance: Option<Value> }
    struct Stock { code: String, name: String, price: Option<Value>, shares: Option<Value>, cost_price: Option<Value>, #[serde(default)] transactions: Vec<Execution> }
    struct Execution { #[serde(rename = "type")] kind: String, qty: Value, price: Value, ts: i64, gross: Option<Value> }
}
fn invalid(msg: impl Into<String>) -> E {
    E::Validation(msg.into())
}
fn decimal(v: &Value) -> R<Decimal> {
    let raw = match v {
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        _ => return Err(invalid("导入数量或金额必须为数字或十进制字符串")),
    };
    let n = Decimal::from_str_exact(&raw)
        .or_else(|_| Decimal::from_scientific(&raw))
        .map_err(|_| invalid("导入数量或金额格式无效"))?;
    let rounded = n.round_dp(8);
    reject!(
        n < Decimal::ZERO
            || n > Decimal::from(1_000_000_000_000_000_i64)
            || (n - rounded).abs() > Decimal::new(1, 12),
        "导入数量或金额超出范围或超过 8 位有效小数"
    );
    Ok(rounded.normalize())
}
fn text(n: Decimal) -> String {
    n.normalize().to_string()
}
fn product(a: Decimal, b: Decimal) -> R<Decimal> {
    a.checked_mul(b)
        .filter(|n| n.scale() <= 8 && *n <= Decimal::from(1_000_000_000_000_000_i64))
        .ok_or_else(|| invalid("导入金额乘积超出范围或超过 8 位小数"))
}
fn push(ds: &mut SyncDataset, name: &str, fields: Value) {
    let t = ds.tables.iter_mut().find(|t| t.name == name).unwrap();
    t.rows.push(
        t.columns
            .iter()
            .map(|c| match &fields[c] {
                Value::String(s) => SyncValue::Text(s.clone()),
                Value::Number(n) => n
                    .as_i64()
                    .map(SyncValue::Integer)
                    .unwrap_or_else(|| SyncValue::Real(n.as_f64().unwrap())),
                Value::Null => SyncValue::Null,
                _ => unreachable!("sync columns are scalars"),
            })
            .collect(),
    );
}
impl Database {
    pub fn import_account_data(&self, data: &Value) -> R<()> {
        let dataset = if data.get("version").is_some() {
            let mut ds = convert(data)?;
            push(
                &mut ds,
                "settings",
                json!({"key":"watch.rules", "value":serde_json::to_string(&self.watch_rules()?)?}),
            );
            ds
        } else {
            serde_json::from_value(data.clone())
                .map_err(|e| invalid(format!("备份格式无效：{e}")))?
        };
        self.import_sync_data(&dataset)
    }
}
fn convert(value: &Value) -> R<SyncDataset> {
    let export: Export = serde_json::from_value(value.clone())
        .map_err(|e| invalid(format!("自选 JSON 格式无效：{e}")))?;
    reject!(
        !matches!(export.version.split('.').next(), Some("1" | "2")),
        "仅支持 version 为 1.x 或 2.x 的自选 JSON"
    );
    DateTime::parse_from_rfc3339(&export.exported_at).map_err(|_| invalid("导出时间格式无效"))?;
    let account = if let Some(accounts) = export.data.accounts {
        let mut ids = HashSet::new();
        reject!(
            accounts.is_empty()
                || accounts
                    .iter()
                    .any(|a| a.id.trim().is_empty() || !ids.insert(a.id.clone())),
            "导入账户为空或账户编号重复"
        );
        reject!(
            accounts.len() > 1 && export.selected_account_id.is_none(),
            "JSON 包含多个账户，请先选择要导入的账户"
        );
        accounts
            .into_iter()
            .find(|a| {
                export
                    .selected_account_id
                    .as_ref()
                    .is_none_or(|id| *id == a.id)
            })
            .ok_or_else(|| invalid("所选导入账户不存在"))?
    } else {
        reject!(export.selected_account_id.is_some(), "所选导入账户不存在");
        Account {
            id: "default".into(),
            name: "导入账户".into(),
            watchlist: export
                .data
                .watchlist
                .ok_or_else(|| invalid("JSON 缺少自选列表"))?,
            fee_config: None,
            cash_tracking_enabled: None,
            cash_balance: None,
        }
    };
    let est_fees = account
        .fee_config
        .as_ref()
        .and_then(|f| f.get("enabled"))
        .is_some_and(|v| v != &Value::Bool(false));
    let name = account.name.trim();
    reject!(
        name.is_empty() || name.chars().count() > 120,
        "导入账户名称须为 1 至 120 字"
    );
    let now = Utc::now().to_rfc3339();
    let mut ds = SyncDataset {
        schema_version: SYNC_DATASET_SCHEMA_VERSION,
        exported_at: export.exported_at,
        tables: SYNC_TABLES
            .iter()
            .map(|s| SyncTable {
                name: s.name.into(),
                columns: s.cols().into_iter().map(str::to_owned).collect(),
                rows: vec![],
            })
            .collect(),
    };
    let (mut symbols, mut watches) = (HashSet::new(), 0);
    for stock in account.watchlist {
        let code = stock.code.trim();
        let symbol = if code.len() == 6 && code.bytes().all(|b| b.is_ascii_digit()) {
            format!(
                "{code}.{}",
                if matches!(code.as_bytes()[0], b'5' | b'6' | b'9') {
                    "SS"
                } else {
                    "SZ"
                }
            )
        } else {
            code.to_uppercase()
        };
        reject!(
            !symbols.insert(symbol.clone()),
            format!("重复证券 {symbol}")
        );
        let class = if is_a_share_stock(&symbol) {
            let input = WatchInput {
                symbol: symbol.clone(),
                name: stock.name.clone(),
                thesis: String::new(),
            }
            .normalize()?;
            watches += 1;
            push(
                &mut ds,
                "watch_entries",
                json!({"symbol":input.symbol,"payload":json!({"symbol":input.symbol,"name":input.name,"thesis":"","createdAt":now,"pinned":false}).to_string(),"refresh_failed":0}),
            );
            "股票"
        } else if is_mainland_fund(&symbol) {
            "基金"
        } else if stock.transactions.is_empty()
            && stock
                .shares
                .as_ref()
                .map(decimal)
                .transpose()?
                .unwrap_or_default()
                .is_zero()
        {
            continue;
        } else {
            return Err(invalid(format!(
                "{}（{}）不是沪深 A 股或场内基金，不能导入持仓",
                stock.name, stock.code
            )));
        };
        import_stock(&mut ds, &stock, &symbol, (name, class, est_fees, &now))
            .map_err(|e| invalid(format!("{}（{}）：{e}", stock.name, stock.code)))?;
    }
    reject!(
        watches > crate::models::watch::MAX_WATCHES,
        "自选 A 股超过 50 家上限"
    );
    if account.cash_tracking_enabled == Some(true) {
        let balances = account
            .cash_balance
            .and_then(|v| v.as_object().cloned())
            .ok_or_else(|| invalid("已启用现金追踪但缺少 cashBalance"))?;
        for (ccy, value) in balances {
            super::validation::validate_currency(&ccy)?;
            let (ccy, amount, id) = (
                ccy.trim().to_ascii_uppercase(),
                decimal(&value)?,
                Uuid::new_v4().to_string(),
            );
            push_holding(
                &mut ds,
                (&id, "", &format!("{ccy} 存款"), "现金", &ccy, &now),
                (amount, Decimal::ZERO, None, None, None),
            );
            push(
                &mut ds,
                "cash_state",
                json!({"currency":ccy,"holding_id":id,"amount":text(amount),"baseline_id":Uuid::new_v4().to_string(),"confirmed_on":crate::models::market::today(),"confirmed_at":now,"needs_reconciliation":1}),
            );
        }
    }
    ds.validate()?;
    Ok(ds)
}
fn import_stock(
    ds: &mut SyncDataset,
    stock: &Stock,
    sym: &str,
    (acct, class, est_fees, now): (&str, &str, bool, &str),
) -> R<()> {
    let (fee_note, id) = (
        if est_fees {
            "；来源启用了手续费估算，估算费用未导入"
        } else {
            ""
        },
        Uuid::new_v4().to_string(),
    );
    let mut ordered: Vec<_> = stock.transactions.iter().enumerate().collect();
    reject!(ordered.len() > 50_000, "交易记录超过 50000 条上限");
    ordered.sort_by_key(|(i, t)| (t.ts, *i));
    let (mut trades, mut sales, mut taxes_by_sale) = (
        vec![],
        HashMap::<(i64, String), Vec<usize>>::new(),
        HashMap::<usize, Vec<&Execution>>::new(),
    );
    for (i, t) in &ordered {
        if t.kind == "sell" {
            sales
                .entry((t.ts, text(decimal(&t.qty)?)))
                .or_default()
                .push(*i);
        }
    }
    for (_, t) in &ordered {
        if t.kind == "dividendTax" {
            let m = sales
                .get(&(t.ts, text(decimal(&t.qty)?)))
                .filter(|xs| xs.len() == 1)
                .ok_or_else(|| invalid("红利税无法唯一匹配卖出记录"))?;
            taxes_by_sale.entry(m[0]).or_default().push(t);
        }
    }
    for (i, t) in &ordered {
        if t.kind == "dividendTax" {
            continue;
        }
        let kind = match t.kind.as_str() {
            "buy" => TradeKind::Buy,
            "sell" => TradeKind::Sell,
            "dividend" => TradeKind::Dividend,
            _ => return Err(invalid(format!("不支持的交易类型 {}", t.kind))),
        };
        let (qty, price) = (decimal(&t.qty)?, decimal(&t.price)?);
        reject!(
            qty <= Decimal::ZERO || !qty.fract().is_zero(),
            "交易及分红股数必须为正整数"
        );
        let (gross, mut taxes) = if kind == TradeKind::Dividend {
            let ps = t.gross.as_ref().map(decimal).transpose()?.unwrap_or(price);
            reject!(ps < price, "税前每股分红不能小于实收每股分红");
            (product(qty, ps)?, product(qty, ps - price)?)
        } else {
            (product(qty, price)?, Decimal::ZERO)
        };
        let mut sources = vec![&stock.transactions[*i]];
        for tax in taxes_by_sale.get(i).into_iter().flatten() {
            taxes = taxes
                .checked_add(decimal(&tax.price)?)
                .ok_or_else(|| invalid("税费溢出"))?;
            sources.push(tax);
        }
        let ts = DateTime::<Utc>::from_timestamp_millis(t.ts)
            .ok_or_else(|| invalid("交易时间戳无效"))?;
        let is_div = kind == TradeKind::Dividend;
        trades.push(HoldingTrade {
            id: Uuid::new_v4().to_string(), holding_id: id.clone(), kind,
            occurred_on: ts.with_timezone(&chrono_tz::Asia::Shanghai).date_naive().to_string(),
            sequence: u32::try_from(trades.len() + 1).map_err(|_| invalid("交易数量超限"))?,
            quantity: if is_div { "0".into() } else { text(qty) }, price: if is_div { "0".into() } else { text(price) },
            gross_amount: text(gross), fees: "0".into(), taxes: text(taxes), currency: "CNY".into(),
            account: acct.into(), external_id: String::new(),
            note: format!("自选 JSON 导入；源记录：{}{fee_note}", serde_json::to_string(&sources.iter().map(|s| json!({"type":s.kind,"qty":s.qty,"price":s.price,"ts":s.ts,"gross":s.gross})).collect::<Vec<_>>())?),
            created_at: ts.to_rfc3339(), updated_at: now.into(),
        });
    }
    let summary = super::trades::position_with_splits(&trades, &[])?;
    let shares = stock.shares.as_ref().map(decimal).transpose()?;
    let (quantity, basis, average) = if trades.is_empty() {
        let q = shares.unwrap_or(Decimal::ZERO);
        reject!(!q.fract().is_zero(), "持仓股数必须为整数");
        if q.is_zero() {
            return Ok(());
        }
        let cost = stock
            .cost_price
            .as_ref()
            .ok_or_else(|| invalid("手工持仓缺少成本价"))
            .and_then(decimal)?;
        (q, product(q, cost)?, cost)
    } else {
        let q = Decimal::from_str_exact(&summary.quantity).unwrap();
        reject!(
            shares.is_some_and(|s| s != q),
            "源 shares 与逐笔交易重放后的股数不一致，请补齐历史"
        );
        (
            q,
            Decimal::from_str_exact(&summary.cost_basis).unwrap(),
            Decimal::from_str_exact(&summary.average_cost).unwrap(),
        )
    };
    let price = stock.price.as_ref().map(decimal).transpose()?;
    reject!(
        quantity > Decimal::ZERO && price.is_none_or(|p| p <= Decimal::ZERO),
        "非零持仓缺少有效的 price 参考价，请核对来源"
    );
    let market = product(quantity, price.unwrap_or(Decimal::ZERO))?;
    push_holding(
        ds,
        (&id, sym, &stock.name, class, "CNY", now),
        (market, basis, Some(quantity), Some(average), price),
    );
    let amounts = HoldingAmounts {
        price_status: "unconfirmed".into(),
        market_value: text(market),
        cost_basis: text(basis),
        quantity: Some(text(quantity)),
        cost_price: Some(text(average)),
        current_price: price.map(text),
    };
    push(
        ds,
        "holding_amounts",
        json!({"holding_id":id,"payload":serde_json::to_string(&amounts)?}),
    );
    for trade in trades {
        push(
            ds,
            "holding_trades",
            json!({"id":trade.id,"holding_id":id,"payload":serde_json::to_string(&trade)?,"created_at":trade.created_at}),
        );
    }
    Ok(())
}
type NumTuple = (
    Decimal,
    Decimal,
    Option<Decimal>,
    Option<Decimal>,
    Option<Decimal>,
);
fn push_holding(
    ds: &mut SyncDataset,
    (id, sym, name, cls, ccy, now): (&str, &str, &str, &str, &str, &str),
    (m, b, q, a, p): NumTuple,
) {
    push(
        ds,
        "holdings",
        json!({"id":id,"symbol":sym,"name":name,"asset_class":cls,"currency":ccy,"market_value":m.to_f64().unwrap(),"cost_basis":b.to_f64().unwrap(),"quantity":q.map(|n|n.to_f64().unwrap()),"cost_price":a.map(|n|n.to_f64().unwrap()),"current_price":p.map(|n|n.to_f64().unwrap()),"target_pct":0,"valuation_date":"","fx_rate_source":"","fx_rate_observed_on":"","created_at":now,"updated_at":now}),
    );
}
