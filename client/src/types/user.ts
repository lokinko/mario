import type { FxRateQuote } from "./market";
export type ProfileField =
  | "monthlyIncome"
  | "monthlyExpense"
  | "emergencyFund"
  | "liabilities"
  | "horizonYears"
  | "maxDrawdownPct";
export type FinancialProfile = Record<ProfileField, number> & {
  providedFields?: ProfileField[] | null;
  exactAmounts?: Record<
    "monthlyIncome" | "monthlyExpense" | "emergencyFund" | "liabilities",
    string
  > | null;
  baseCurrency: string;
};
export type Holding = Record<
  | "id"
  | "symbol"
  | "name"
  | "currency"
  | "valuationDate"
  | "fxRateSource"
  | "fxRateObservedOn",
  string
> & {
  exactValues?: HoldingAmounts;
  assetClass: "现金" | "债券" | "股票" | "基金" | "黄金" | "其他" | "期权";
  marketValue: number;
  costBasis: number;
  costPrice?: number | null;
  quantity?: number | null;
  currentPrice?: number | null;
  targetPct: number;
  fxRateToBase: number | null;
};
export type HoldingValuationEvidence = Record<
  | "holdingId"
  | "symbol"
  | "currency"
  | "requestedOn"
  | "observedOn"
  | "providerCode"
  | "providerName"
  | "exchange"
  | "micCode"
  | "instrumentType"
  | "priceBasis"
  | "sourceUrl"
  | "methodologyUrl"
  | "disclaimer"
  | "capturedAt",
  string
> &
  Record<"quantity" | "unitPrice" | "marketValue" | "stalenessDays", number>;
export type RiskFinding = Record<"title" | "detail" | "action", string> & {
  level: "high" | "medium" | "low";
};
export type OptionContract = Record<
  "underlyingId" | "account" | "strike" | "expiresOn" | "multiplier",
  string
> & { optionType: "call" | "put"; side: "long" | "short" };
export type StockOptionTotals = Record<
  | "marketValue"
  | "costBasis"
  | "optionSettledProfit"
  | "optionUnrealizedProfit",
  string
> &
  Record<"unrealizedProfit" | "settledProfit", string | null> & {
    usable: boolean;
    openContracts: number;
  };
export interface Snapshot {
  optionContracts?: Record<string, OptionContract>;
  stockOptionTotals?: Record<string, StockOptionTotals>;
  accounting?: {
    totalValue: string | null;
    holdings: Record<string, AccountingHolding>;
    investments: AccountingTotals;
    cash: AccountingTotals;
  } | null;
  corporateActions?: {
    id: string;
    holdingId: string;
    split: Record<"effectiveOn" | "numerator" | "denominator", string>;
    applied: boolean;
    dismissed?: boolean;
    userDeclared?: boolean;
    symbol?: string;
    sourceUrl: string;
  }[];
  cashBalances?: (Record<
    | "currency"
    | "holdingId"
    | "amount"
    | "baselineId"
    | "confirmedOn"
    | "confirmedAt",
    string
  > & { needsReconciliation: boolean })[];
  priceRefreshErrors?: string[];
  holdingTrades?: HoldingTrade[];
  holdingTradeSummaries?: Record<string, HoldingTradeSummary>;
  clearedTradeHoldings?: string[];
  holdingRevisions?: Record<string, string>;
  profile: FinancialProfile;
  holdings: Holding[];
  holdingValuations: HoldingValuationEvidence[];
  findings: RiskFinding[];
  totalValue: number;
  emergencyMonths: number;
  concentrationPct: number;
  valuationStatus: PortfolioValuationStatus;
  plan: PortfolioPlan;
  updatedAt: string;
}
export type HoldingAmounts = Record<"marketValue" | "costBasis", string> &
  Record<"quantity" | "costPrice" | "currentPrice", string | null> & {
    priceStatus?: string;
  };
export type AccountingHolding = HoldingAmounts &
  Record<"fxRate" | "unrealizedProfit" | "settledProfit", string | null> & {
    usable: boolean;
  };
export type AccountingTotals = Record<
  "value" | "cost" | "unrealized" | "realized",
  { value: string | null; missing: number }
>;
export type HoldingTradeKind = "buy" | "sell" | "dividend" | "expire";
export type HoldingTradeFields = Record<
  | "occurredOn"
  | "quantity"
  | "price"
  | "grossAmount"
  | "fees"
  | "taxes"
  | "account"
  | "externalId"
  | "note",
  string
> & { kind: HoldingTradeKind; sequence: number };
export type HoldingTrade = HoldingTradeFields &
  Record<"id" | "holdingId" | "currency" | "createdAt" | "updatedAt", string>;
export type TradeSecurityInput = Record<
  "name" | "symbol" | "currency",
  string
> & { option?: OptionContract; assetClass: Holding["assetClass"] };
export type HoldingTradeInput = HoldingTradeFields & {
  requestId: string;
  holdingId: string;
  expectedRevision: string | null;
  newHolding: TradeSecurityInput | null;
};
export type HoldingTradeUpdateInput = HoldingTradeFields & {
  expectedRevision: string;
};
export type HoldingTradeDeleteInput = { expectedRevision: string };
export type HoldingTradeSummary = Record<
  | "account"
  | "quantity"
  | "costBasis"
  | "averageCost"
  | "realizedProfit"
  | "dividendIncome"
  | "settledProfit"
  | "totalFees"
  | "totalTaxes"
  | "netCashFlow",
  string
> & { profits: Record<string, string>; cashFlows: Record<string, string> };
export interface PortfolioValuationStatus {
  baseCurrency: string;
  comparable: boolean;
  missingFxHoldings: string[];
  undatedHoldingCount: number;
  valuationDates: string[];
  alignedValuationDate: string | null;
  issues: DataIssue[];
}
export type IssueCode =
  | "missingFxRate"
  | "pendingCorporateAction"
  | "quarantinedTrades"
  | "cashNeedsReconciliation"
  | "invalidTargetWeights";
export interface DataIssue {
  code: IssueCode;
  holdingIds: string[];
  currency: string | null;
  message: string;
}
export type PortfolioPlan = Record<
  | "monthlySurplus"
  | "modeledAnnualReturnPct"
  | "modeledAnnualVolatilityPct"
  | "stressLossPct"
  | "riskCapacityPct"
  | "targetTotalPct",
  number
> & {
  exactMonthlySurplus?: string | null;
  riskStatus: "within" | "near" | "over" | "insufficient";
  rebalancing: RebalanceAction[];
  rebalancingBlockedBy: IssueCode[];
  excludedHoldingIds: string[];
  asOf: string | null;
  assumptions: string;
};
export type RebalanceAction = Record<
  "currentPct" | "targetPct" | "deviationPct" | "amount",
  number
> & {
  exactAmount?: string | null;
  holdingId: string;
  name: string;
  direction: "增加" | "减少";
};
export type ResearchEvidenceTags = Record<"assetName" | "category", string>;
export type ResearchEvidenceInput = Partial<ResearchEvidenceTags> & {
  content: string;
  attachments?: { name: string; dataBase64: string }[];
};
export interface ResearchAttachment {
  id: string;
  name: string;
  byteSize: number;
  extractionNote: string;
}
export type ResearchEvidenceFields = Record<
  | "assetName"
  | "title"
  | "publisher"
  | "sourceUrl"
  | "asOfDate"
  | "claim"
  | "notes",
  string
> & {
  sourceTier: "一手来源" | "二手研究" | "媒体报道" | "用户资料（待核实）";
  evidenceType:
    | "公司披露"
    | "监管文件"
    | "数据发布"
    | "研究报告"
    | "新闻"
    | "其他"
    | "user_source_text";
  stance: "支持" | "反驳" | "背景";
};
export type ResearchEvidence = ResearchEvidenceFields & {
  attachments?: ResearchAttachment[];
  category?: string;
  id: string;
  active: boolean;
  capturedAt: string;
};
export interface AutoSyncResult {
  state: "synced" | "signed_out" | "busy";
  sync?: { localUpdated?: boolean } | null;
}
export interface DailyAsset {
  accounting?: AccountingHolding | null;
  exactBaseValue?: string | null;
  holding: Holding;
  confirmedOn: string | null;
  carried: boolean;
  removed: boolean;
  baseValue: number | null;
  previousDayChange?: number | null;
  pctPointChange?: number | null;
  changeKind?: string;
}
export interface DailyRecord {
  exactTotalAssets?: string | null;
  exactLiabilities?: string;
  exactNetAssets?: string | null;
  day: string;
  baseCurrency: string;
  totalAssets: number | null;
  liabilities: number;
  netAssets: number | null;
  carried: boolean;
  assets: DailyAsset[];
  missingFx: string[];
  previousDayChange: number | null;
}
export interface DailyHistory {
  timezone: string;
  today: string;
  records: DailyRecord[];
  nextBefore: string | null;
}
export interface FxBook {
  baseCurrency: string;
  checkedAt: number;
  requestedOn: string;
  quotes: FxRateQuote[];
  manual: Record<
    string,
    { exactRate?: string | null; rate: number; observedOn: string }
  >;
  error: string;
}
export type InvestmentMethodology = {
  prompt: string;
  defaultPrompt: string;
  maxLength: number;
};
