import * as T from "@testing-library/react";
import type { WatchBoard, WatchRules } from "../api/watch";
import type { AnalysisSettings, ModelConfig } from "../types/ai";
import type * as U from "../types/user";
export * from "@testing-library/react";
export const defaultRules: WatchRules = {
  minYieldBps: 500,
  daily: { reference: "lower", mode: "near", offsetBps: 200 },
  weekly: { reference: "middle", mode: "at_or_below", offsetBps: 0 },
};
export const analysisSettings: AnalysisSettings = {
  workflow: "council",
  webSearch: false,
  contextSelection: {
    includeProfile: true,
    includeHoldings: true,
    includeEvidence: true,
    includeMemory: true,
  },
};
export const click = (name: string | RegExp, role = "button") =>
  T.fireEvent.click(T.screen.getByRole(role, { name }));
export const fill = (el: HTMLElement | string | RegExp, value: string) =>
  T.fireEvent.change(
    typeof el === "string" || el instanceof RegExp
      ? T.screen.getByLabelText(el)
      : el,
    { target: { value } },
  );
export const btn = (name: string | RegExp, role = "button") =>
  T.screen.getByRole(role, { name }) as HTMLButtonElement;
export const emptyPortfolio = {
  daily: {
    timezone: "Asia/Shanghai",
    today: "2026-09-13",
    records: [],
    nextBefore: null,
  },
  dividend: {
    baseCurrency: "CNY",
    since: "2025-09-13",
    value: "0",
    assetsPct: null,
    missing: [],
  },
  allocation: { baseCurrency: "CNY", byClass: [], byIndustry: [], missing: 0 },
  fx: {
    baseCurrency: "CNY",
    checkedAt: 0,
    requestedOn: "2026-09-13",
    quotes: [],
    manual: {},
    error: "",
  },
  history: { records: [], quarantine: null },
};
export const emptyCatalog = (industries: unknown[] = []) => ({
  revision: 1,
  canEdit: false,
  catalog: { version: 7, verifiedOn: "2026-11-18", industries },
  rows: [],
  rules: defaultRules,
});
export const emptyFeed = {
  timezone: "Asia/Shanghai",
  unreadCount: 0,
  settings: {
    enabled: true,
    scheduleTime: "07:30",
    scope: "holdingsAndWatch" as const,
    webSearch: true,
  },
  runs: [],
  items: [],
};
const zm = (v = "0") => ({ value: v, missing: 0 });
export const mkTotals = (v = "0", c = "0", u = "0", r = "0") => ({
  value: zm(v),
  cost: zm(c),
  unrealized: zm(u),
  realized: zm(r),
});
export const mkHolding = (patch: Partial<U.Holding> = {}): U.Holding => ({
  id: "h1",
  symbol: "600900.SS",
  name: "长江电力",
  assetClass: "股票",
  marketValue: 30000,
  costBasis: 25000,
  targetPct: 0,
  currency: "CNY",
  fxRateToBase: null,
  valuationDate: "2026-12-05",
  fxRateSource: "",
  fxRateObservedOn: "",
  quantity: 1000,
  costPrice: 25,
  currentPrice: 30,
  ...patch,
});
export const mkTradeSummary = (
  patch: Partial<U.HoldingTradeSummary> = {},
): U.HoldingTradeSummary => ({
  account: "华泰证券",
  quantity: "1000",
  costBasis: "25000",
  averageCost: "25",
  realizedProfit: "0",
  dividendIncome: "0",
  settledProfit: "0",
  totalFees: "0",
  totalTaxes: "0",
  netCashFlow: "-25000",
  profits: {},
  cashFlows: {},
  ...patch,
});
export function mkAccHolding(
  first?: U.Holding | Partial<U.AccountingHolding>,
  second: Partial<U.AccountingHolding> = {},
): U.AccountingHolding {
  const isH = first && "assetClass" in first;
  const h = isH ? first : mkHolding();
  const patch = isH ? second : (first ?? {});
  const cash = h.assetClass === "现金";
  const s = (n?: number | null) => (cash || n == null ? null : String(n));
  return {
    priceStatus: "confirmed",
    marketValue: String(h.marketValue),
    costBasis: String(cash ? h.marketValue : h.costBasis),
    quantity: s(h.quantity),
    costPrice: s(h.costPrice),
    currentPrice: s(h.currentPrice),
    fxRate:
      h.currency === "CNY"
        ? "1"
        : h.fxRateToBase != null
          ? String(h.fxRateToBase)
          : null,
    unrealizedProfit: cash ? null : String(h.marketValue - h.costBasis),
    settledProfit: cash ? null : "0",
    usable: true,
    ...patch,
  };
}
export const mkSnapshot = (patch: Partial<U.Snapshot> = {}): U.Snapshot => ({
  profile: {
    monthlyIncome: 0,
    monthlyExpense: 0,
    emergencyFund: 0,
    liabilities: 0,
    horizonYears: 5,
    maxDrawdownPct: 15,
    baseCurrency: "CNY",
  },
  holdings: [],
  holdingValuations: [],
  findings: [
    {
      level: "low",
      title: "未发现明显的规则型风险",
      detail: "这不表示组合没有风险，只表示当前输入未触发基础检查。",
      action: "继续完善目标、持仓和决策记录。",
    },
  ],
  totalValue: 0,
  emergencyMonths: 0,
  concentrationPct: 0,
  valuationStatus: {
    baseCurrency: "CNY",
    comparable: true,
    missingFxHoldings: [],
    undatedHoldingCount: 0,
    valuationDates: [],
    alignedValuationDate: null,
    issues: [],
  },
  plan: {
    monthlySurplus: 0,
    modeledAnnualReturnPct: 4.2,
    modeledAnnualVolatilityPct: 8,
    stressLossPct: 0,
    riskCapacityPct: 15,
    riskStatus: "insufficient",
    rebalancing: [],
    assumptions:
      "基于当前资产类别的长期示例假设，执行 2000 次可重复模拟；不含税费、通胀、资产相关性突变和未来收入变化，不是收益预测。",
    rebalancingBlockedBy: [],
    excludedHoldingIds: [],
    asOf: null,
    targetTotalPct: 0,
  },
  updatedAt: "2026-09-09T13:27:16.676237+00:00",
  accounting: {
    totalValue: "0",
    holdings: {},
    investments: mkTotals(),
    cash: mkTotals(),
  },
  ...patch,
});
export const mkModel = (patch: Partial<ModelConfig> = {}): ModelConfig =>
  ({
    provider: "openai-responses",
    endpoint: "https://api.openai.com/v1",
    model: "gpt-5.4",
    hasApiKey: true,
    apiKeyHint: "sk-***",
    ...patch,
  }) as ModelConfig;
export const mkWatchBoard = (patch: Partial<WatchBoard> = {}): WatchBoard => ({
  rules: structuredClone(defaultRules),
  defaultRules: structuredClone(defaultRules),
  rows: [],
  weekly: [],
  weekStart: "2026-11-02",
  weekEnd: "2026-11-08",
  ...patch,
});
export const mkEvidence = (
  patch: Partial<U.ResearchEvidence> = {},
): U.ResearchEvidence => ({
  id: "ev-1",
  assetName: "招商银行 600036.SS",
  title: "2026年报摘要",
  publisher: "用户保存的原始资料",
  sourceUrl: "",
  sourceTier: "用户资料（待核实）",
  evidenceType: "user_source_text",
  stance: "背景",
  asOfDate: "2026-10-11",
  claim: "营收稳健增长，分红比例提升。",
  notes: "",
  active: true,
  capturedAt: "2026-10-11T01:00:00Z",
  category: "年报",
  ...patch,
});
