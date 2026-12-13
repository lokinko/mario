//! Public catalogue contracts; no account metadata is stored in public snapshots.
use super::{dividend_prices, rules::WatchRules, DividendPrice, Observation, WatchInput};
use crate::{AppError, AppResult};
use std::collections::{BTreeMap, BTreeSet};
dto! {
    #[serde(deny_unknown_fields)] pub struct Catalog { pub version: u32, pub verified_on: String, pub industries: Vec<Industry> }
    #[serde(deny_unknown_fields)] pub struct Industry { pub id: String, pub name: String, pub companies: Vec<Company> }
    #[derive(PartialEq, Eq)] #[serde(deny_unknown_fields)] pub struct Company { pub symbol: String, pub name: String, #[serde(default)] pub sources: Vec<String>, #[serde(default, skip_serializing_if = "Option::is_none")] pub sources_checked_on: Option<String> }
    #[derive(Default)] #[serde(deny_unknown_fields)] pub struct CatalogSnapshot { pub latest: Option<Observation>, pub checked_at: Option<String>, pub checked_for: Option<String>, pub refresh_failed: bool }
}
sdto! {
    pub struct CatalogRow { pub screen: Option<super::screen::Screen>, pub company: Company, pub industry_id: String, #[serde(flatten)] pub snapshot: CatalogSnapshot, pub dividend_prices: Vec<DividendPrice> }
    pub struct CatalogBoard { pub revision: i64, pub can_edit: bool, pub catalog: Catalog, pub rows: Vec<CatalogRow>, pub rules: WatchRules }
}
const DIVIDEND_ETF_GROUP: &str = "dividend-etfs";
#[derive(serde::Deserialize)]
struct RetiredBatch {
    sources: BTreeMap<String, String>,
    companies: BTreeMap<String, (String, Vec<String>)>,
}
impl RetiredBatch {
    fn v7() -> AppResult<Self> {
        Ok(serde_json::from_str(include_str!(
            "../../../data/watch-catalog-retired-v7.json"
        ))?)
    }
    fn unchanged(&self, c: &Company) -> bool {
        let Some((name, ids)) = self.companies.get(&c.symbol) else {
            return false;
        };
        if *name != c.name {
            return false;
        }
        if c.sources_checked_on.is_none() {
            return ids.len() == c.sources.len()
                && ids
                    .iter()
                    .zip(&c.sources)
                    .all(|(id, url)| self.sources.get(id) == Some(url));
        }
        // v7 metadata repair only wrote the exchange profile followed by a CNINFO annual report.
        let code = &c.symbol[..6];
        let profile = if c.symbol.ends_with(".SS") {
            format!("https://www.sse.com.cn/assortment/stock/list/info/company/index.shtml?COMPANY_CODE={code}")
        } else if c.symbol.ends_with(".SZ") {
            format!("https://www.szse.cn/certificate/individual/index.html?code={code}")
        } else {
            return false;
        };
        matches!(c.sources.as_slice(), [url, report]
            if *url == profile
                && report.starts_with("https://static.cninfo.com.cn/finalpage/")
                && report.ends_with(".PDF"))
    }
}
impl Company {
    fn validate_identity(&self) -> AppResult<()> {
        if let Some(code) = self.symbol.strip_suffix(".BJ") {
            if code.len() == 6
                && code.starts_with("920")
                && code.bytes().all(|b| b.is_ascii_digit())
                && !self.name.is_empty()
                && self.name.trim() == self.name
                && self.name.chars().count() <= 80
            {
                return Ok(());
            }
        } else {
            let input = WatchInput {
                symbol: self.symbol.clone(),
                name: self.name.clone(),
                thesis: String::new(),
            }
            .normalize()?;
            if input.symbol == self.symbol && input.name == self.name {
                return Ok(());
            }
        }
        Err(AppError::Validation("行业目录公司代码或名称无效".into()))
    }
}
impl From<crate::models::market::securities::SecuritySources> for Company {
    fn from(s: crate::models::market::securities::SecuritySources) -> Self {
        Self {
            symbol: s.symbol,
            name: s.name,
            sources: s.sources,
            sources_checked_on: s.sources_checked_on,
        }
    }
}
impl Catalog {
    pub fn bundled() -> AppResult<Self> {
        Self::parse(include_str!("../../../data/watch-catalog.json"))
    }
    pub fn parse(json: &str) -> AppResult<Self> {
        let c: Self = serde_json::from_str(json)?;
        c.validate()?;
        Ok(c)
    }
    pub fn validate(&self) -> AppResult<()> {
        let (mut industries, mut symbols) = (BTreeSet::new(), BTreeSet::new());
        reject!(
            !matches!(self.version, 1..=8)
                || chrono::NaiveDate::parse_from_str(&self.verified_on, "%Y-%m-%d").is_err()
                || self.industries.is_empty(),
            "行业目录版本或核查日期无效"
        );
        for ind in &self.industries {
            reject!(
                ind.id.is_empty()
                    || !ind.id.bytes().all(|c| c.is_ascii_lowercase() || c == b'-')
                    || !industries.insert(&ind.id)
                    || ind.name.trim().is_empty(),
                "行业目录分组无效或重复"
            );
            for c in &ind.companies {
                c.validate_identity()?;
                if !symbols.insert(&c.symbol)
                    || (c.sources_checked_on.is_some() && c.sources.len() < 2)
                    || c.sources_checked_on
                        .as_ref()
                        .is_some_and(|d| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").is_err())
                    || c.sources.iter().any(|s| {
                        !s.starts_with("https://")
                            || s.len() <= 8
                            || s.chars().any(char::is_whitespace)
                    })
                {
                    return Err(AppError::Validation(
                        "行业目录公司身份、来源或唯一性无效".into(),
                    ));
                }
            }
        }
        Ok(())
    }
    fn existing_symbols(&self) -> BTreeSet<String> {
        self.industries
            .iter()
            .flat_map(|i| &i.companies)
            .map(|c| c.symbol.clone())
            .collect()
    }
    fn apply_additions(
        &mut self,
        seed: &Catalog,
        json: &str,
        group_only: Option<&str>,
        next_version: u32,
    ) -> AppResult<()> {
        let requested: BTreeSet<String> = serde_json::from_str(json)?;
        let mut existing = self.existing_symbols();
        if let Some(gid) = group_only {
            let tpl = seed.industry(gid)?;
            if !self.industries.iter().any(|i| i.id == tpl.id) {
                self.industries.push(Industry {
                    id: tpl.id.clone(),
                    name: tpl.name.clone(),
                    companies: vec![],
                });
            }
            let target = self.industries.iter_mut().find(|i| i.id == tpl.id).unwrap();
            for c in &tpl.companies {
                if requested.contains(&c.symbol) && existing.insert(c.symbol.clone()) {
                    target.companies.push(c.clone());
                }
            }
        } else {
            for tpl in &seed.industries {
                for c in &tpl.companies {
                    if requested.contains(&c.symbol) && existing.insert(c.symbol.clone()) {
                        let target = self
                            .industries
                            .iter_mut()
                            .find(|i| i.id == tpl.id)
                            .ok_or_else(|| {
                                AppError::Validation("旧目录领域不完整，请保留原数据核对".into())
                            })?;
                        target.companies.push(c.clone());
                    }
                }
            }
        }
        self.version = next_version;
        Ok(())
    }
    /// Apply each explicitly authorized catalogue release once, preserving later removals.
    pub fn upgrade(&mut self, seed: &Catalog) -> AppResult<bool> {
        if self.version == seed.version {
            return Ok(false);
        }
        if self.version == 1 {
            self.upgrade_v1(seed)?;
        }
        let steps: [(u32, &str, Option<&str>); 4] = [
            (
                3,
                include_str!("../../../data/watch-catalog-screened-additions-20261107.json"),
                None,
            ),
            (
                4,
                include_str!("../../../data/watch-catalog-broker-additions-20261107.json"),
                Some("brokers"),
            ),
            (
                5,
                include_str!("../../../data/watch-catalog-quality-additions-20261116.json"),
                None,
            ),
            (
                6,
                include_str!("../../../data/watch-catalog-consumer-additions-20261116.json"),
                None,
            ),
        ];
        for (target_v, json, group_only) in steps {
            if self.version == target_v - 1 && seed.version >= target_v {
                self.apply_additions(seed, json, group_only, target_v)?;
            }
        }
        // Older installations go straight from v6 to v8. Never insert the retired group.
        if self.version == 7 && seed.version == 8 {
            self.retire_index_members()?;
        }
        if matches!(self.version, 6 | 7) && seed.version == 8 {
            self.version = 8;
        }
        reject!(self.version != seed.version, "目录升级版本不受支持");
        self.verified_on.clone_from(&seed.verified_on);
        self.validate()?;
        Ok(true)
    }
    fn retire_index_members(&mut self) -> AppResult<()> {
        let retired = RetiredBatch::v7()?;
        self.industries.retain_mut(|group| {
            if group.id == DIVIDEND_ETF_GROUP {
                group.companies.retain(|c| !retired.unchanged(c));
                return !group.companies.is_empty();
            }
            true
        });
        Ok(())
    }
    fn upgrade_v1(&mut self, seed: &Catalog) -> AppResult<()> {
        let requested: BTreeSet<String> = serde_json::from_str(include_str!(
            "../../../data/watch-catalog-additions-20261107.json"
        ))?;
        let mut groups = std::mem::take(&mut self.industries);
        for g in &mut groups {
            match g.id.as_str() {
                "coal" | "oil" => {
                    g.id = "energy".into();
                    g.name = "能源".into();
                }
                "highways" => {
                    g.id = "transport".into();
                    g.name = "运输".into();
                }
                "appliances" => g.name = "白色家电".into(),
                _ => {}
            }
        }
        for tpl in seed
            .industries
            .iter()
            .filter(|i| i.id != DIVIDEND_ETF_GROUP)
        {
            let mut companies = Vec::new();
            for g in &mut groups {
                let mut retained = Vec::new();
                for c in g.companies.drain(..) {
                    let target = seed
                        .industries
                        .iter()
                        .find(|i| i.companies.iter().any(|x| x.symbol == c.symbol));
                    let belongs = if requested.contains(&c.symbol) {
                        target.is_some_and(|i| i.id == tpl.id)
                    } else {
                        g.id == tpl.id
                    };
                    if belongs {
                        companies.push(c);
                    } else {
                        retained.push(c);
                    }
                }
                g.companies = retained;
            }
            for c in &tpl.companies {
                if requested.contains(&c.symbol) && !companies.iter().any(|x| x.symbol == c.symbol)
                {
                    companies.push(c.clone());
                }
            }
            self.industries.push(Industry {
                id: tpl.id.clone(),
                name: tpl.name.clone(),
                companies,
            });
        }
        reject!(
            groups.iter().any(|g| !g.companies.is_empty()),
            "旧公共目录包含无法迁移的领域，请保留原数据核对"
        );
        self.version = 2;
        self.validate()
    }
    pub fn industry(&self, id: &str) -> AppResult<&Industry> {
        self.industries
            .iter()
            .find(|i| i.id == id)
            .ok_or_else(|| AppError::Validation("行业不存在".into()))
    }
}
impl CatalogRow {
    pub fn apply_rules(&mut self, rules: &WatchRules) {
        if let Some(o) = &mut self.snapshot.latest {
            o.apply_rules(rules);
        }
        self.dividend_prices = dividend_prices(self.snapshot.latest.as_ref());
    }
    pub fn new(company: Company, industry_id: String, snapshot: CatalogSnapshot) -> Self {
        let dividend_prices = dividend_prices(snapshot.latest.as_ref());
        Self {
            screen: None,
            company,
            industry_id,
            snapshot,
            dividend_prices,
        }
    }
}
impl CatalogBoard {
    pub fn apply_rules(&mut self, rules: WatchRules) {
        self.rules = rules;
        for row in &mut self.rows {
            row.apply_rules(&rules);
        }
    }
    pub fn new(catalog: Catalog, rows: Vec<CatalogRow>, revision: i64) -> Self {
        Self {
            revision,
            can_edit: false,
            catalog,
            rows,
            rules: WatchRules::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn v7() -> Catalog {
        let mut catalog = Catalog::bundled().unwrap();
        let retired = RetiredBatch::v7().unwrap();
        assert_eq!(retired.companies.len(), 193);
        catalog.version = 7;
        catalog.industries.push(Industry {
            id: DIVIDEND_ETF_GROUP.into(),
            name: "红利 ETF 成分".into(),
            companies: retired
                .companies
                .into_iter()
                .map(|(symbol, (name, ids))| Company {
                    symbol,
                    name,
                    sources: ids
                        .into_iter()
                        .map(|id| retired.sources[&id].clone())
                        .collect(),
                    sources_checked_on: None,
                })
                .collect(),
        });
        catalog.validate().unwrap();
        catalog
    }
    #[test]
    fn v8_retires_only_seeded_members_and_skips_v7_for_older_installations() {
        let seed = Catalog::bundled().unwrap();
        assert_eq!(
            (
                seed.version,
                seed.industries.len(),
                seed.existing_symbols().len()
            ),
            (8, 11, 70)
        );
        let mut old = v7();
        let first = &mut old.industries.last_mut().unwrap().companies[0];
        first.sources = vec![
            "https://www.szse.cn/certificate/individual/index.html?code=000001".into(),
            "https://static.cninfo.com.cn/finalpage/2026/test.PDF".into(),
        ];
        first.sources_checked_on = Some("2026-11-20".into());
        assert!(old.upgrade(&seed).unwrap());
        assert_eq!(old.existing_symbols(), seed.existing_symbols());
        assert!(old.industry(DIVIDEND_ETF_GROUP).is_err());
        assert!(!old.upgrade(&seed).unwrap());
        old.version = 6;
        old.industries[0].companies.pop();
        assert!(old.upgrade(&seed).unwrap());
        assert_eq!(old.existing_symbols().len(), 69);
    }

    #[test]
    fn v8_keeps_manual_edits_including_renames_moves_and_deletions() {
        let mut old = v7();
        let deleted = old.industries[0].companies.pop().unwrap().symbol;
        let group = old.industries.last_mut().unwrap();
        let moved = group.companies.pop().unwrap();
        group.companies[0].name = "人工名称".into();
        group.companies[1].sources = vec!["https://oss-ch.csindex.com.cn/static/html/csindex/public/uploads/file/autofile/cons/other.xls".into()];
        group.companies.push(Company {
            symbol: "600456.SS".into(),
            name: "人工新增".into(),
            sources: vec![],
            sources_checked_on: None,
        });
        old.industries[1].companies.push(moved.clone());
        let seed = Catalog::bundled().unwrap();
        assert!(old.upgrade(&seed).unwrap());
        assert_eq!(old.industries[1].companies.last().unwrap(), &moved);
        assert!(!old.existing_symbols().contains(&deleted));
        assert_eq!(old.industry(DIVIDEND_ETF_GROUP).unwrap().companies.len(), 3);
        assert!(!old.upgrade(&seed).unwrap());
    }
}
