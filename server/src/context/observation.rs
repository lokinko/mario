//! Compact Markdown observation excerpts; full source JSON remains in the audit catalog.
use crate::models::analysis::AnalysisEvidenceReference;
use crate::models::watch::{rules::WatchRules, Band, WatchStatus};
use serde_json::Value;
use std::fmt::Write;
const NORMAL_BUDGET: usize = 2_000;
const EXTENDED_BUDGET: usize = 4_000;
fn enum_str(v: impl serde::Serialize) -> String {
    serde_json::to_value(v)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}
fn fmt_f64(v: f64) -> String {
    if !v.is_finite() {
        return "-".into();
    }
    let s = format!("{v:.4}");
    let t = s.trim_end_matches('0').trim_end_matches('.');
    if matches!(t, "" | "-0") {
        "0".into()
    } else {
        t.into()
    }
}
fn fmt_val(v: Option<&Value>) -> String {
    match v {
        Some(Value::Number(n)) => n.as_f64().map(fmt_f64).unwrap_or_else(|| n.to_string()),
        Some(Value::String(s)) if !s.trim().is_empty() => {
            s.trim().replace('|', "/").replace(['\r', '\n'], " ")
        }
        Some(Value::Bool(b)) => b.to_string(),
        _ => "-".into(),
    }
}
fn fmt_bps(bps: i64) -> String {
    format!("{}%", fmt_f64(bps as f64 / 100.0))
}
fn fmt_rule_row(r: &[Value]) -> String {
    if r.len() < 7 {
        return r
            .iter()
            .map(|v| fmt_val(Some(v)))
            .collect::<Vec<_>>()
            .join("/");
    }
    let bps = |i: usize| {
        r[i].as_i64()
            .map(fmt_bps)
            .unwrap_or_else(|| fmt_val(Some(&r[i])))
    };
    let fv = |i: usize| fmt_val(Some(&r[i]));
    format!(
        "股息>={}, 日:{}/{}({}), 周:{}/{}({})",
        bps(0),
        fv(2),
        fv(1),
        bps(3),
        fv(5),
        fv(4),
        bps(6)
    )
}
fn write_band(o: &mut String, lbl: &str, band: &Option<Band>) {
    let Some(b) = band else {
        let _ = writeln!(o, "{lbl}: 无");
        return;
    };
    let dist = b
        .distance_pct
        .map(|d| format!("{}%", fmt_f64(d)))
        .unwrap_or_else(|| "-".into());
    let _ = writeln!(
        o,
        "{lbl}({}, {}): 下{} / 中{} / 上{} / 距{dist}",
        enum_str(b.reference),
        if b.matches_rule {
            "达标"
        } else {
            "未达标"
        },
        fmt_f64(b.lower),
        fmt_f64(b.middle),
        fmt_f64(b.upper)
    );
}
st! { struct Draft<'a> { symbol: &'a str, date: &'a str, status: String, rules: WatchRules, daily: Option<Band>, weekly: Option<Band>, price: Option<String>, yield_pct: Option<String>, yield_matches: Option<bool>, dps: Option<String>, basis: Option<String>, issues: Vec<String>, week_rows: Vec<Vec<Value>>, week_total: usize, week_rules: Vec<Vec<Value>>, div_events: Vec<(String, String)>, div_total: usize, omitted: Vec<&'static str> } }
impl Draft<'_> {
    fn render(&self) -> String {
        let mut o = String::with_capacity(1024);
        let _ = write!(
            o,
            "标的: {} | 观察日: {} | 状态: {}",
            self.symbol, self.date, self.status
        );
        if let Some(p) = &self.price {
            let _ = write!(o, " | 现价: {p}");
        }
        if let Some(y) = &self.yield_pct {
            let tag = match self.yield_matches {
                Some(true) => "(达标)",
                Some(false) => "(未达标)",
                None => "",
            };
            let _ = write!(o, " | 股息率: {y}%{tag}");
        }
        if let Some(d) = &self.dps {
            let _ = write!(o, " | 每股TTM分红: {d}");
        }
        let (r, d, w) = (&self.rules, &self.rules.daily, &self.rules.weekly);
        let _ = writeln!(
            o,
            "\n当前规则: 股息>={}; 日:{}/{}({}); 周:{}/{}({})",
            fmt_bps(r.min_yield_bps.into()),
            enum_str(d.mode),
            enum_str(d.reference),
            fmt_bps(d.offset_bps.into()),
            enum_str(w.mode),
            enum_str(w.reference),
            fmt_bps(w.offset_bps.into())
        );
        write_band(&mut o, "日线BOLL", &self.daily);
        write_band(&mut o, "周线BOLL", &self.weekly);
        if let Some(b) = &self.basis {
            let _ = writeln!(o, "分红基准: {b}");
        }
        if !self.issues.is_empty() {
            let _ = writeln!(o, "数据提示: {}", self.issues.join("；"));
        }
        let wom = self.week_total.saturating_sub(self.week_rows.len());
        if !self.week_rows.is_empty() {
            let _ = if wom > 0 {
                writeln!(
                    o,
                    "本周观察({}/{}天, 省略最早{}天):",
                    self.week_rows.len(),
                    self.week_total,
                    wom
                )
            } else {
                writeln!(o, "本周观察({}天):", self.week_rows.len())
            };
            o.push_str("| 日期 | 状态 | 现价 | 股息率% | 日距% | 周距% | 规则 |\n| --- | --- | --- | --- | --- | --- | --- |\n");
            for row in &self.week_rows {
                let rule = row
                    .get(6)
                    .and_then(Value::as_u64)
                    .map(|i| format!("#{i}"))
                    .unwrap_or_else(|| "-".into());
                let _ = writeln!(
                    o,
                    "| {} | {} | {} | {} | {} | {} | {rule} |",
                    fmt_val(row.first()),
                    fmt_val(row.get(1)),
                    fmt_val(row.get(2)),
                    fmt_val(row.get(3)),
                    fmt_val(row.get(4)),
                    fmt_val(row.get(5))
                );
            }
            if !self.week_rules.is_empty() {
                let s = self
                    .week_rules
                    .iter()
                    .enumerate()
                    .map(|(i, x)| format!("#{i} {}", fmt_rule_row(x)))
                    .collect::<Vec<_>>()
                    .join("；");
                let _ = writeln!(o, "本周规则: {s}");
            }
        } else if self.week_total > 0 {
            let _ = writeln!(o, "本周观察(0/{0}天, 省略全部{0}天)", self.week_total);
        }
        let dom = self.div_total.saturating_sub(self.div_events.len());
        if !self.div_events.is_empty() {
            let _ = if dom > 0 {
                writeln!(
                    o,
                    "分红记录(展示{}/{}条, 省略{}条):",
                    self.div_events.len(),
                    self.div_total,
                    dom
                )
            } else {
                writeln!(o, "分红记录({}条):", self.div_events.len())
            };
            o.push_str("| 除权日 | 每10股派现 |\n| --- | --- |\n");
            for (dt, c) in &self.div_events {
                let _ = writeln!(o, "| {dt} | {c} |");
            }
        } else if self.div_total > 0 {
            let _ = writeln!(o, "分红记录(展示0/{0}条, 省略{0}条)", self.div_total);
        }
        if !self.omitted.is_empty() {
            let _ = writeln!(o, "已省略超长字段: {}", self.omitted.join(", "));
        }
        if o.ends_with('\n') {
            o.pop();
        }
        o
    }
}
pub fn observation_excerpt(source: &AnalysisEvidenceReference) -> Option<String> {
    if source.evidence_type != "watch_observation" {
        return None;
    }
    let full: Value = serde_json::from_str(&source.claim).ok()?;
    let f = (full["kind"] == "mario_watch_observation_v1")
        .then(|| full.get("modelFacts")?.as_object())??;
    let (symbol, date) = (f.get("symbol")?.as_str()?, f.get("observedOn")?.as_str()?);
    if source.id != format!("watch-{symbol}-{date}")
        || source.as_of_date != date
        || full["originalFacts"]["latest"]["symbol"] != symbol
        || full["originalFacts"]["latest"]["observedOn"] != date
        || !["rules", "daily", "weekly", "status", "thisWeek"]
            .iter()
            .all(|k| f.contains_key(*k))
        || date.parse::<chrono::NaiveDate>().is_err()
        || symbol.len() != 9
        || !symbol.get(..6)?.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let status = enum_str(serde_json::from_value::<WatchStatus>(f.get("status")?.clone()).ok()?);
    if status.is_empty() {
        return None;
    }
    let div_events: Vec<_> = f
        .get("dividendEvents")?
        .as_array()?
        .iter()
        .map(|ev| {
            (
                fmt_val(ev.get("exDate")),
                fmt_val(ev.get("cashPerTen").or_else(|| ev.get("amount"))),
            )
        })
        .collect();
    let week = f.get("thisWeek")?.as_object()?;
    let arr_rows = |v: Option<&Value>| -> Vec<Vec<Value>> {
        v.and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .map(|r| r.as_array().cloned().unwrap_or_default())
                    .collect()
            })
            .unwrap_or_default()
    };
    let week_rows = arr_rows(week.get("rows"));
    let (div_total, week_total) = (div_events.len(), week_rows.len());
    let week_rules = if week_total == 0 {
        Vec::new()
    } else {
        arr_rows(week.get("rules"))
    };
    let basis = f.get("dividendBasis").and_then(|v| match v {
        Value::Object(m) => {
            let p: Vec<_> = [("asOf", "截至", false), ("fetchedAt", "获取", true)]
                .into_iter()
                .filter_map(|(k, lbl, clip)| {
                    let s = m.get(k).and_then(Value::as_str).filter(|s| !s.is_empty())?;
                    Some(format!(
                        "{lbl}{}",
                        if clip { s.get(..10).unwrap_or(s) } else { s }
                    ))
                })
                .collect();
            (!p.is_empty()).then(|| p.join(" / "))
        }
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().into()),
        _ => None,
    });
    let issues = f
        .get("issues")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let opt = |k| f.get(k).filter(|v| !v.is_null()).map(|v| fmt_val(Some(v)));
    let mut d = Draft {
        symbol,
        date,
        status,
        rules: serde_json::from_value(f.get("rules")?.clone()).ok()?,
        daily: serde_json::from_value(f.get("daily")?.clone()).ok()?,
        weekly: serde_json::from_value(f.get("weekly")?.clone()).ok()?,
        price: opt("price"),
        yield_pct: opt("yieldPct"),
        yield_matches: f.get("yieldMatchesRule").and_then(Value::as_bool),
        dps: opt("dividendPerShare"),
        basis,
        issues,
        week_rows,
        week_total,
        week_rules,
        div_events,
        div_total,
        omitted: Vec::new(),
    };
    loop {
        let r = d.render();
        if r.chars().count() <= NORMAL_BUDGET {
            return Some(r);
        }
        if d.div_events.pop().is_none() {
            break;
        }
    }
    let over = |k: &str| {
        f.get(k)
            .is_some_and(|v| v.to_string().chars().count() > 1_000)
    };
    if d.basis.as_ref().is_some_and(|s| s.chars().count() > 200) || over("dividendBasis") {
        d.basis = None;
        d.omitted.push("dividendBasis");
    }
    if over("issues") {
        d.issues.clear();
        d.omitted.push("issues");
    }
    if d.dps.as_ref().is_some_and(|s| s.chars().count() > 200) {
        d.dps = None;
        d.omitted.push("dividendPerShare");
    }
    let mut out = d.render();
    while out.chars().count() > EXTENDED_BUDGET && !d.week_rows.is_empty() {
        d.week_rows.remove(0);
        if d.week_rows.is_empty() {
            d.week_rules.clear();
        }
        out = d.render();
    }
    for step in 0..5 {
        if out.chars().count() <= EXTENDED_BUDGET {
            break;
        }
        let dropped = match step {
            0 if d.basis.take().is_some() => Some("dividendBasis"),
            1 if !d.issues.is_empty() => {
                d.issues.clear();
                Some("issues")
            }
            2 if d.dps.take().is_some() => Some("dividendPerShare"),
            3 if d.yield_pct.take().is_some() => {
                d.yield_matches = None;
                Some("yieldPct")
            }
            4 if d.price.take().is_some() => Some("price"),
            _ => None,
        };
        if let Some(name) = dropped {
            d.omitted.push(name);
            out = d.render();
        }
    }
    Some(out)
}
