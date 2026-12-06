//! Domain routing, research checks, and adaptive execution-mode selection from frozen authorized inputs.
use crate::models::{analysis::AnalysisRequest, council::ExecutionMode};
use crate::models::{market::canonical_symbol, research::ResearchEvidence};
use serde_json::{json, Value};
en! { #[derive(Debug, Clone, Copy, PartialEq, Eq)] pub enum InvestmentDomain { DividendDiscussion, EquityValuation, ExitOrRebalance, PortfolioAllocation, CashflowAndDebt, OptionsOrHedging, MacroOrSector, GeneralFinance, } }
type DomainRow = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
    &'static [&'static str],
);
const SPECS: [DomainRow; 8] = [
    (
        "dividend_discussion", "红利与分红可持续性",
        "重点核查分红可持续性：严格区分已实施TTM与未来分红情景、普通分红与特别分红、公司每股派息与个人实际到账；结合同期盈利、经营现金流、资本开支或金融业监管资本评估覆盖能力，并正面处理长期需求放缓等最强反方。",
        "优先检索公司官方最新分红公告与派息政策、普通与特别分红拆分、同期盈利与经营现金流及资本开支覆盖数据、长期需求与行业反方风险。",
        &[
            "先按已保存规则与实际观察日解释市场条件；技术位置只产生关注状态，不证明低估。历史记录按当时规则，缺记录日期不补造。",
            "核对已实施TTM分红与未来承诺、普通与特别分红及其来源；没有公告区分时保持未知。普通分红情景必须标明假设，不替换观察使用的实际TTM。",
            "用同期间公司披露核查盈利、经营现金流和派息，结合资本开支、债务或监管资本需要判断覆盖；银行等金融企业不能机械套用非金融公司的自由现金流标准。",
            "列明长期需求和分红持续性的支持、最强反方及尚缺原文；引用模型摘要不能升级为已核查公司原文。指出哪项新证据会改变结论。",
            "区分当前价格的股息率、持仓成本口径、未来分红情景与个人实际到账；股息率不是总回报。情景引用当前精确股数与参考价及其日期、复权口径，不能从最近20笔交易反推完整持仓，不能直接混用前复权参考价和公司每股现金分红。",
            "个人适用性只用本轮授权的当前持仓与现金状态；未授权或缺数时说明对应判断边界，不猜买入数量、仓位上限或交易动机。给与本题有关的核查或等待触发条件，不要求完成所有研究才能继续观察。",
        ],
        &["dividend_composition_and_commitment", "cash_coverage_and_capital_needs", "long_term_demand_and_counterevidence", "price_and_yield_basis"],
    ),
    (
        "equity_valuation", "个股估值与基本面",
        "重点核查基本面质量与估值安全边际：拆解商业模式与盈利驱动（区分周期波动与结构性趋势），写清估值指标口径与隐含增长假设，核对资产负债表、自由现金流与资本开支约束，明确最能推翻多头逻辑的证伪指标。",
        "优先检索公司最新年报/季报核心营收与盈利质量、现金流与资产负债表、主流估值口径及历史区间、行业竞争与看空反方证据。",
        &[
            "核对标的商业模式、核心盈利驱动与盈利质量，区分周期波动与结构性趋势；缺少同期财报原文时保持未知。",
            "核对当前估值口径（如PE/PB/EV或自由现金流收益率）及其隐含增长与利润率假设，不把价格下跌或历史低位直接等同于低估。",
            "核查资产负债表韧性、资本开支、债务到期与现金流转化能力，识别稀释、商誉或再融资等关键脆弱点。",
            "列明最强反方（看空情景与关键证伪指标），并结合本轮授权持仓与风险边界给出明确的核查或等待条件。",
        ],
        &["business_model_and_earnings_quality", "valuation_and_margin_of_safety", "balance_sheet_and_cash_flow", "key_risks_and_bear_case"],
    ),
    (
        "exit_or_rebalance", "卖出、止损与换仓决策",
        "重点围绕前瞻风险收益比评估卖出、止损、加减仓与换仓：彻底剥离已发生的账面浮亏沉没成本（不以“等回本”为持有理由），核算仓位上限、交易与税费摩擦、卖款留存组合或转出提款的不同分母口径，给出可复核的分批触发条件。",
        "优先检索标的近期基本面逻辑变化、业绩或重大风险公告、替代标的/行业比较数据以及市场主要分歧。",
        &[
            "区分已发生的沉没成本与前瞻风险收益比：绝不把账面浮亏或“等回本”当作继续持有的理由。",
            "核查卖出或换仓的核心触发依据（基本面逻辑证伪、估值透支赔率、单标的超配或流动性刚需），避免情绪化操作。",
            "核对资金去向与分母口径：卖款留存组合再平衡按原总值测算；用于提款、消费或还债须按转出后的新组合总值与现金缺口联动重算，并评估交易与税费摩擦。",
            "给出清晰的分批执行或继续持有的可复核触发条件，并指出何种新事实会推翻当前动作。",
        ],
        &["thesis_invalidation_and_opportunity_cost", "position_sizing_and_rebalancing", "transaction_and_tax_friction"],
    ),
    (
        "portfolio_allocation", "资产配置与组合风控",
        "重点评估全组合资产配置与风险预算：检查单一标的、单一行业及币种集中度，对齐应急备用金、负债与刚性用款期限，检验极端回撤压力下的组合承受力，并权衡存量调仓摩擦与增量结余再平衡。",
        "优先检索当前组合主要资产类别的历史波动与相关性特征、分散配置基准及跨币种汇率风险要点。",
        &[
            "核对当前组合的资产类别、单一标的、行业及币种集中度，并明确缺汇率、未估值或隔离项造成的汇总边界。",
            "对照授权的应急备用金、月净结余、负债与刚性用款期限，核查短期流动资金是否与权益波动充分隔离。",
            "评估组合在显著回撤情景下的承受力与风险预算匹配度，识别隐性高相关敞口。",
            "比较“增量结余修补低配”与“存量减仓再平衡”的摩擦成本，给出可落地的仓位边界或观察触发条件。",
        ],
        &["asset_allocation_and_diversification", "concentration_and_drawdown_risk", "currency_and_correlation_exposure"],
    ),
    (
        "cashflow_and_debt", "现金流、负债与流动性",
        "重点核算流动性安全垫与负债成本：明确应急备用金月数与刚性用款期限，比较确定性负债利率与风险资产预期回报及流动性期权价值，避免对月支出中已包含的正常还款重复扣减。",
        "优先检索贷款利率政策、提前还贷规则或低波动现金管理工具的一般公开规则（不臆造个人合同条款或法规数字）。",
        &[
            "核对授权的现金余额、月收支、净结余与应急覆盖月数，明确已计入月支出的正常还款不重复扣减。",
            "比较提前还贷的确定性利息节省与保留流动性/再投资的机会成本，并区分短期刚性用款与长期闲置资金。",
            "对缺失的贷款利率、违约金条款或具体用款时间保持未知并标明假设，给出基于关键阈值的分步安排。",
        ],
        &["investment_horizon_and_liquidity"],
    ),
    (
        "options_or_hedging", "期权与对冲风险控制",
        "重点评估期权与对冲策略的风险收益不对称性：核查保证金占用、尾部最大亏损、行权指派/踏空成本与除息提前行权风险，并与“直接减仓或增持现金”等简单替代方案对比净成本与复杂度。",
        "优先检索标的近期波动率水平、除息日期、期权合约标准规则与对冲成本参考。",
        &[
            "核对标的价格、行权价、到期日、合约乘数与当前期权/正股仓位，确认履约现金或正股足额覆盖，严防无保护尾部风险。",
            "拆解权利金收益与隐含风险（标的下跌接盘成本、上涨踏空成本、除息提前行权与流动性滑点）。",
            "与直接减仓、持有现金或分批限价单等简单替代方案对比净收益风险比，明确适用与放弃条件。",
        ],
        &["options_payoff_and_tail_risk", "assignment_and_dividend_risk", "hedging_cost_vs_simple_alternatives"],
    ),
    (
        "macro_or_sector", "宏观与行业周期传导",
        "重点梳理宏观变量（利率、通胀、汇率、关税、政策）或行业周期到组合持仓的具体传导链条：区分基准情景与反向情景，避免泛泛宏大叙事，识别决定方向切换的先行跟踪指标。",
        "优先检索最新宏观利率/汇率/政策官方发布、行业供需与价格周期数据及市场主流多空分歧。",
        &[
            "将宏观变量或行业变化落到具体传导链条（折现率、商品价格、单位毛利、汇率换算），不作泛泛宏大叙事。",
            "核对当前授权持仓对该宏观或行业因子的实际敞口大小与敏感度，区分直接影响与情绪扰动。",
            "给出基准情景与反向情景的双向评估及可观察的先行跟踪指标，不把单一宏观预测当确定事实。",
        ],
        &["macro_transmission_channels", "sector_cycle_and_supply_demand", "portfolio_sensitivity_and_leading_indicators"],
    ),
    (
        "general_finance", "通用财务与资料核查",
        "直接围绕用户问题核对授权资料、数据口径或金融概念：结论简洁准确，不强行扩写无关交易或配置方案。",
        "仅针对问题涉及的金融概念、规则口径或一般公开背景检索权威解释。",
        &["直接核对本轮授权资料、数据口径或金融概念，准确指出可用数据与缺失边界，不扩写无关财务方案。"],
        &["general_finance"],
    ),
];
const KW_DIV: &str = "股息,分红,红利,派息,买点,BOLL";
const KW_OPT: &str =
    "期权,备兑,卖沽,认购,认沽,行权价,行权,到期日,对冲,保证金,滚仓,看涨期权,看跌期权";
const KW_EXIT: &str =
    "减仓,减持,卖出,清仓,止损,止盈,割肉,换仓,调仓,加仓,补仓,套牢,浮亏,回本,高抛,再平衡,亏损";
const KW_CASH: &str =
    "负债,贷款,还贷,房贷,提前还,利息,应急,结余,收入,支出,备用金,期限,年后,用钱,用款,购房,教育金";
const KW_MACRO: &str = "宏观,降息,加息,美联储,央行,通胀,通缩,国债收益率,美债,关税,衰退,行业周期,周期拐点,政策冲击,汇率波动";
const KW_ALLOC: &str = "资产配置,组合,配置比例,集中度,集中风险,风险预算,回撤,风险摘要,检查风险,检查持仓,持仓体检,分散,股债,相关性,汇率敞口,仓位";
const KW_VAL: &str = "估值,市盈率,市净率,护城河,商业模式,财报,年报,季报,盈利质量,毛利率,自由现金流,资本开支,安全边际,值不值得,值得投资,值得买,值得研究,值得进一步研究,贵不贵,基本面,业绩";
const KW_DEC: &str = "要不要,该不该,是否,怎么,如何,应该,建议,方案,值不值得,值得,能不能,可以买,买不买,卖不卖,先还,分配,安排,调整,配置,加仓,减仓,减持,卖出,买入,止损,止盈,换仓,调仓,补仓,对冲,目标,对比,比较,评估,分析,复盘,核查,检查风险,风险摘要,讨论,持续,维持,贵不贵,影响";
fn any_in(text: &str, csv: &str) -> bool {
    csv.split(',').any(|t| text.contains(t))
}
fn any_tok(text: &str, csv: &str) -> bool {
    csv.split(',').any(|t| contains_ascii_token(text, t))
}
fn is_concept(q: &str) -> bool {
    any_in(q, "什么是,是什么意思,有何区别,有什么区别,的区别,怎么理解,如何理解,概念,定义是什么,怎么计算,怎么算的,计算公式是什么")
        && !any_in(q, "要不要,该不该,买,卖,加仓,减仓,止损,换仓,调仓,还贷,配置,分配,值得,我应该,我的,组合,持仓")
}
fn is_lookup(q: &str) -> bool {
    any_in(q, "够几个月,是多少,有多少,占多少,占比多少,有哪些缺,缺什么数据,缺少哪些,缺少汇率,数据状态,资料状态,口径是什么,统计口径,查看当前,列一下,汇总一下,总市值,现金有多少,含税吗,算不算")
        && !any_in(q, "要不要,该不该,怎么补,怎么配,怎么分,怎么调,如何安排,建议,方案,加仓,减仓,卖出,买入,止损,换仓,提前还,值得,持续")
}
pub fn is_general_finance_question(q: &str) -> bool {
    !any_in(&q.to_uppercase(), KW_DIV)
        && (any_in(q, KW_CASH) || any_in(q, KW_EXIT) || any_in(q, KW_ALLOC))
}
pub fn retrieval_questions(request: &AnalysisRequest) -> Vec<&str> {
    let mut qs = vec![request.question.as_str()];
    if let Some(prev) = &request.previous_turn {
        qs.push(prev.question.as_str());
        qs.extend(prev.earlier_questions.iter().rev().map(String::as_str));
    }
    qs
}
pub fn mentions_company(text: &str, name: &str, symbol: &str) -> bool {
    let name = name.trim();
    if !name.is_empty() && !name.bytes().all(|b| b.is_ascii_digit()) && text.contains(name) {
        return true;
    }
    let sym = symbol.trim();
    if sym.is_empty() {
        return false;
    }
    if let Some(a) = ashare_symbol(sym) {
        return scan_six_digit(text, false).contains(&a);
    }
    if let Some(h) = hk_symbol(sym) {
        return explicit_hk_symbols(text).contains(&h);
    }
    if sym.is_ascii() {
        contains_ascii_token(text, sym)
    } else {
        text.contains(sym)
    }
}
fn push_unique(out: &mut Vec<String>, sym: String) {
    if !out.contains(&sym) {
        out.push(sym);
    }
}
fn scan_six_digit(text: &str, include_funds: bool) -> Vec<String> {
    let mut out = Vec::new();
    for (start, _) in text.match_indices(|c: char| c.is_ascii_digit()) {
        if text[..start]
            .chars()
            .next_back()
            .is_some_and(|c| c.is_ascii_digit())
        {
            continue;
        }
        let tail = &text[start..];
        let Some(code) = tail
            .get(..6)
            .filter(|c| c.bytes().all(|b| b.is_ascii_digit()))
        else {
            continue;
        };
        if tail.as_bytes().get(6).is_some_and(u8::is_ascii_digit) {
            continue;
        }
        if tail[6..].starts_with('.') {
            if let Some(sfx) = tail.get(6..9) {
                let raw = format!("{code}{sfx}");
                if let Some(a) = ashare_symbol(&raw) {
                    push_unique(&mut out, a);
                } else if include_funds
                    && !tail
                        .as_bytes()
                        .get(9)
                        .is_some_and(u8::is_ascii_alphanumeric)
                {
                    if let Ok(norm) = canonical_symbol(&raw) {
                        if crate::models::market::is_mainland_fund(&norm) {
                            push_unique(&mut out, norm);
                        }
                    }
                }
            }
            continue;
        }
        let ex = match &code[..2] {
            "60" | "68" => "SS",
            "00" | "30" => "SZ",
            _ => continue,
        };
        let after = tail[6..].trim_start();
        let before =
            text[..start].trim_end_matches(|c: char| c.is_whitespace() || "：:=为是".contains(c));
        let skip = "元,万,亿,份,手,%,％,人民币,美元,港币,港元,CNY,USD,HKD"
            .split(',')
            .any(|u| after.starts_with(u))
            || (after.starts_with('股')
                && !"股息,股价,股票,股份"
                    .split(',')
                    .any(|t| after.starts_with(t)))
            || "现金,余额,金额,收入,支出,市值,成本,负债,数量"
                .split(',')
                .any(|l| before.ends_with(l));
        if !skip {
            push_unique(&mut out, format!("{code}.{ex}"));
        }
    }
    out
}
pub fn explicit_market_symbols(text: &str) -> Vec<String> {
    let mut out = scan_six_digit(text, true);
    for s in explicit_hk_symbols(text)
        .into_iter()
        .chain(explicit_cashtag_symbols(text))
    {
        push_unique(&mut out, s);
    }
    out
}
fn explicit_hk_symbols(text: &str) -> Vec<String> {
    let (mut out, upper, mut off) = (Vec::new(), text.to_ascii_uppercase(), 0);
    while let Some(pos) = upper[off..].find(".HK") {
        let dot = off + pos;
        off = dot + 3;
        if upper
            .as_bytes()
            .get(off)
            .is_some_and(u8::is_ascii_alphanumeric)
        {
            continue;
        }
        let pfx = &upper[..dot];
        let ds = pfx
            .rfind(|c: char| !c.is_ascii_digit())
            .map_or(0, |i| i + 1);
        let d = &pfx[ds..];
        if (1..=5).contains(&d.len())
            && !pfx[..ds]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_ascii_alphanumeric())
        {
            if let Some(n) = hk_symbol(&format!("{d}.HK")) {
                push_unique(&mut out, n);
            }
        }
    }
    out
}
fn explicit_cashtag_symbols(text: &str) -> Vec<String> {
    const SKIP: &str = "USD,CNY,HKD,EUR,JPY,GBP,ETF,LOF,REIT,PE,PB,PS,ROE,ROA,ROIC,TTM,FCF,EPS,BPS,DCF,IPO,BOLL,MACD,RSI,API,AI,JSON,CSV,HTTP,PUT,CALL,IV,NAV,AUM,CAGR,CPI,GDP";
    let (mut out, bytes) = (Vec::new(), text.as_bytes());
    for (i, &b) in bytes.iter().enumerate() {
        if b != b'$' || (i > 0 && bytes[i - 1].is_ascii_alphanumeric()) {
            continue;
        }
        let tail = &text[i + 1..];
        let len = tail
            .bytes()
            .take_while(|c| c.is_ascii_alphanumeric() || matches!(*c, b'-' | b'.'))
            .count();
        if !(1..=10).contains(&len) || !tail.as_bytes()[0].is_ascii_alphabetic() {
            continue;
        }
        let u = tail[..len].to_ascii_uppercase();
        if !SKIP.split(',').any(|s| s == u) {
            if let Ok(n) = canonical_symbol(&u) {
                push_unique(&mut out, n);
            }
        }
    }
    out
}
fn contains_ascii_token(text: &str, token: &str) -> bool {
    if token.is_empty() {
        return false;
    }
    let (hay, needle) = (text.to_ascii_uppercase(), token.to_ascii_uppercase());
    let (bytes, mut off) = (hay.as_bytes(), 0);
    while let Some(pos) = hay[off..].find(&needle) {
        let (s, e) = (off + pos, off + pos + needle.len());
        if (s == 0 || !bytes[s - 1].is_ascii_alphanumeric())
            && (e == bytes.len() || !bytes[e].is_ascii_alphanumeric())
        {
            return true;
        }
        off = s + 1;
    }
    false
}
fn ashare_symbol(s: &str) -> Option<String> {
    let n = s.to_ascii_uppercase().replace(".SH", ".SS");
    let (c, ex) = n.split_once('.')?;
    (c.len() == 6
        && c.bytes().all(|b| b.is_ascii_digit())
        && matches!((ex, &c[..2]), ("SS", "60" | "68") | ("SZ", "00" | "30")))
    .then_some(n)
}
fn hk_symbol(s: &str) -> Option<String> {
    let n = s.trim().to_ascii_uppercase();
    let d = n.strip_suffix(".HK")?;
    ((1..=5).contains(&d.len()) && d.bytes().all(|b| b.is_ascii_digit()))
        .then(|| format!("{:04}.HK", d.parse::<u32>().unwrap_or_default()))
}
fn normalize_public_symbol(s: &str) -> Option<String> {
    if let Some(a) = ashare_symbol(s).or_else(|| hk_symbol(s)) {
        return Some(a);
    }
    let c = canonical_symbol(s.trim()).ok()?;
    if crate::models::market::is_mainland_fund(&c) {
        return Some(c);
    }
    ((1..=8).contains(&c.len())
        && c.as_bytes()[0].is_ascii_alphabetic()
        && c.bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || matches!(b, b'-' | b'.')))
    .then_some(c)
}
fn companies(
    req: &AnalysisRequest,
    cands: &[ResearchEvidence],
    facts: &Value,
) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if req.context_selection.include_evidence {
        for item in cands {
            let sym = item
                .id
                .strip_prefix("watch-")
                .and_then(|s| s.split('-').next())
                .and_then(normalize_public_symbol)
                .or_else(|| {
                    item.asset_name
                        .split(|c: char| c.is_whitespace() || "（）()".contains(c))
                        .find_map(normalize_public_symbol)
                });
            if let Some(sym) = sym {
                let name = item.asset_name.replace(&sym, "").trim().to_owned();
                out.push((if name.is_empty() { sym.clone() } else { name }, sym));
            }
        }
    }
    if req.context_selection.include_holdings {
        for h in facts["holdings"]
            .as_object()
            .into_iter()
            .flat_map(|v| v.values())
        {
            if let (Some(n), Some(s)) = (
                h["name"].as_str(),
                h["symbol"].as_str().and_then(normalize_public_symbol),
            ) {
                out.push((n.into(), s));
            }
        }
    }
    out
}
pub fn subject_question<'a>(
    req: &'a AnalysisRequest,
    cands: &[ResearchEvidence],
    facts: &Value,
) -> Option<&'a str> {
    let cs = companies(req, cands, facts);
    let hit = |q: &str| {
        !explicit_market_symbols(q).is_empty() || cs.iter().any(|(n, s)| mentions_company(q, n, s))
    };
    if hit(&req.question)
        || is_general_finance_question(&req.question)
        || is_concept(&req.question)
        || is_lookup(&req.question)
    {
        return Some(&req.question);
    }
    retrieval_questions(req)
        .into_iter()
        .skip(1)
        .find(|q| hit(q))
}
pub fn retrieval_query(req: &AnalysisRequest, cands: &[ResearchEvidence], facts: &Value) -> String {
    match subject_question(req, cands, facts) {
        Some(s) if s != req.question => format!("{}\n{s}", req.question),
        _ => req.question.clone(),
    }
}
pub fn build_discussion(req: &AnalysisRequest, cands: &[ResearchEvidence], facts: &Value) -> Value {
    let q = &req.question;
    let subject = subject_question(req, cands, facts).unwrap_or(q);
    let simple = is_concept(q) || is_lookup(q);
    let mut selected = if simple {
        Vec::new()
    } else {
        explicit_market_symbols(subject)
    };
    if selected.is_empty() && !simple {
        selected.extend(
            companies(req, cands, facts)
                .into_iter()
                .filter_map(|(n, s)| mentions_company(subject, &n, &s).then_some(s)),
        );
    }
    selected.sort();
    selected.dedup();
    let watch_co = req.context_selection.include_evidence
        && selected.iter().any(|s| {
            cands
                .iter()
                .any(|i| i.id.starts_with(&format!("watch-{s}-")))
        });
    let div = |t: &str| any_in(&t.to_uppercase(), KW_DIV);
    let domain = if simple {
        InvestmentDomain::GeneralFinance
    } else if any_in(q, KW_MACRO) && selected.is_empty() && !watch_co {
        InvestmentDomain::MacroOrSector
    } else if div(q) || div(subject) || watch_co {
        InvestmentDomain::DividendDiscussion
    } else if any_in(q, KW_OPT) || any_tok(q, "put,call,covered") {
        InvestmentDomain::OptionsOrHedging
    } else if any_in(q, KW_EXIT) {
        InvestmentDomain::ExitOrRebalance
    } else if any_in(q, KW_CASH) {
        InvestmentDomain::CashflowAndDebt
    } else if any_in(q, KW_MACRO) {
        InvestmentDomain::MacroOrSector
    } else if any_in(q, KW_ALLOC) {
        InvestmentDomain::PortfolioAllocation
    } else if any_in(q, KW_VAL) || any_tok(q, "pe,pb,roe,roic,fcf,dcf") || !selected.is_empty() {
        InvestmentDomain::EquityValuation
    } else {
        InvestmentDomain::GeneralFinance
    };
    let (id, label, focus, search, checks, base_topics) = SPECS[domain as usize];
    let topics: Vec<&'static str> = if domain == InvestmentDomain::CashflowAndDebt {
        vec![if any_in(q, "负债,贷款,还贷,房贷,提前还,利息") {
            "debt_interest_and_repayment_costs"
        } else if any_in(q, "应急,结余,收入,支出,备用金") {
            "emergency_liquidity_and_cash_flow"
        } else {
            "investment_horizon_and_liquidity"
        }]
    } else {
        base_topics.to_vec()
    };
    let qt = q.trim();
    let multi = qt.matches(['？', '?']).count() > 1
        || qt.matches(['；', ';']).count() > 1
        || qt.chars().count() >= 60;
    let (mode, reason) = if is_concept(qt) && !multi {
        (
            ExecutionMode::Fast,
            "属于概念/术语解释类轻量问题，启用精简快速模式".into(),
        )
    } else if is_lookup(qt) && !multi {
        (
            ExecutionMode::Fast,
            "属于资料状态或口径核查类轻量问题，启用精简快速模式".into(),
        )
    } else if domain != InvestmentDomain::GeneralFinance {
        (
            ExecutionMode::Council,
            format!("识别到「{label}」专业投研场景，启用完整投委会评议"),
        )
    } else if !selected.is_empty() {
        (
            ExecutionMode::Council,
            "涉及具体投资标的评估，启用完整投委会评议".into(),
        )
    } else if req.context_selection.include_evidence && !cands.is_empty() {
        (
            ExecutionMode::Council,
            "包含授权研究资料需交叉印证，启用完整投委会评议".into(),
        )
    } else if multi || any_in(qt, KW_DEC) || req.previous_turn.is_some() {
        (
            ExecutionMode::Council,
            "涉及投资判断或多轮讨论，启用完整投委会评议".into(),
        )
    } else {
        (
            ExecutionMode::Fast,
            "属于轻量一般查询且无复杂决策权衡，启用精简快速模式".into(),
        )
    };
    let strategy = super::strategy::build_strategy_context(domain, q, facts, &selected);
    json!({
        "kind": id, "domainLabel": label, "executionMode": mode, "routeReason": reason, "frameworkFocus": focus,
        "investmentStrategy": strategy,
        "publicResearch": {
            "domain": id, "domainLabel": label,
            "companies": selected.into_iter().map(|s| json!({"symbol": s})).collect::<Vec<_>>(),
            "topics": topics, "guidance": search,
        },
        "researchChecks": checks,
    })
}
