import { httpRequest, sendJson } from "../lib/httpClient";
const enc = encodeURIComponent;
export interface WatchInput {
  symbol: string;
  name: string;
  thesis: string;
}
export interface WatchEntry extends WatchInput {
  createdAt: string;
  pinned: boolean;
  gridPlan?: WatchGridPlan;
}
export type GridSizeUnit = "amount" | "budgetPct";
export interface WatchGridPlan {
  budget: string;
  basePrice: string;
  sizeUnit: GridSizeUnit;
  levels: { price: string; size: string }[];
}
export interface WatchGridProjection {
  topPrice: string | null;
  levels: {
    price: string;
    side: "buy" | "sell";
    targetAmount: string;
    shares: number;
    amount: string;
    cumulativeAmount: string | null;
    budgetPct: string | null;
  }[];
  scenarios: {
    deepestPrice: string;
    investedAmount: string;
    budgetPct: string;
    boughtShares: number;
    averageCost: string;
    baseProfit: string;
    baseReturnPct: string;
    soldShares: number;
    remainingShares: number;
    saleProceeds: string;
    topProfit: string | null;
    topReturnPct: string | null;
  }[];
}
export type BandReference = "lower" | "middle" | "upper";
export interface BandRule {
  reference: BandReference;
  mode: "near" | "at_or_below" | "at_or_above";
  offsetBps: number;
}
export interface WatchRules {
  minYieldBps: number;
  daily: BandRule;
  weekly: BandRule;
}
export interface Band {
  lower: number;
  middle: number;
  upper: number;
  distancePct: number | null;
  reference: BandReference;
  matchesRule: boolean;
}
export type WatchStatus = "attention" | "waiting" | "incomplete";
export interface WatchTrendPoint {
  day: string;
  close: number | null;
  weeklyLower: number | null;
  weeklyMiddle: number | null;
  weeklyUpper: number | null;
  monthlyMiddle: number | null;
  ma20: number | null;
  ma60: number | null;
  goldenCross: boolean;
  provisional: boolean;
}
export type WatchIssue =
  | "price_unavailable"
  | "daily_history_incomplete"
  | "weekly_history_incomplete"
  | "dividend_unavailable"
  | "non_positive_band";
export interface Observation {
  rules: WatchRules;
  yieldMatchesRule: boolean | null;
  symbol: string;
  observedOn: string;
  checkedAt: string;
  price: number | null;
  dividendPerShare: string | null;
  yieldPct: number | null;
  daily: Band | null;
  weekly: Band | null;
  status: WatchStatus;
  issues: WatchIssue[];
  sources: string[];
  dividendEvents: {
    reportDate?: string;
    exDate: string;
    cashPerTen: string;
    bonusPerTen: string;
    transferPerTen: string;
  }[];
  dividendBasis?: { asOf: string; fetchedAt: string } | null;
  dividendHistory?: {
    start: string;
    end: string;
    events: Observation["dividendEvents"];
  } | null;
  trends?: WatchTrendPoint[] | null;
  trendWindowYears?: number;
  priceRevision?: string;
}
export interface WatchScreen {
  referenceDay: string | null;
  gap: {
    condition: "yield" | "daily" | "weekly";
    boundary: number | null;
    changePct: number | null;
  } | null;
  continuousDividends: boolean | null;
  profitable: boolean | null;
  roePassed: boolean | null;
  averageRoe: string | null;
  lastReportYear: number | null;
  dividendAsOf: string | null;
  annualRefreshFailed: boolean;
  evidence?: {
    dividends: {
      year: number;
      paid: boolean | null;
      events: Observation["dividendEvents"];
    }[];
    dividendSources: string[];
    dividendFetchedAt: string | null;
    reports: {
      period: string;
      disclosedOn: string;
      adjustedProfit: string | null;
      weightedRoe: string | null;
    }[];
    annualSource: string | null;
    fetchedAt: string | null;
  };
}
export interface WatchMarketRow {
  screen?: WatchScreen | null;
  checkedFor?: string | null;
  latest: Observation | null;
  dividendPrices: DividendPrice[];
  checkedAt: string | null;
  refreshFailed: boolean;
}
export interface WatchRow extends WatchMarketRow {
  entry: WatchEntry;
  previousClose?: { day: string; checks: [boolean, boolean, boolean] } | null;
  gridProjection?: WatchGridProjection | null;
  alert: boolean;
}
export interface CatalogCompany {
  symbol: string;
  name: string;
  sources: string[];
  sourcesCheckedOn?: string;
}
export interface WatchIndustry {
  id: string;
  name: string;
  companies: CatalogCompany[];
}
export interface CatalogRow extends WatchMarketRow {
  company: CatalogCompany;
  industryId: string;
  checkedFor: string | null;
}
export interface CatalogBoard {
  revision: number;
  canEdit: boolean;
  catalog: { version: number; verifiedOn: string; industries: WatchIndustry[] };
  rows: CatalogRow[];
  rules: WatchRules;
}
export interface DividendPrice {
  yieldPct: number;
  price: string;
  reached: boolean | null;
  changePct: number | null;
}
export interface WatchBoard {
  defaultRules: WatchRules;
  rows: WatchRow[];
  weekly: Observation[];
  weekStart: string;
  weekEnd: string;
  rules: WatchRules;
}
export const getWatchBoard = () => httpRequest<WatchBoard>("/watch");
export const getWatchDetail = (s: string, signal?: AbortSignal) =>
  httpRequest<WatchRow>(`/watch/${enc(s)}/observation`, { signal });
export const getWatchCatalogDetail = (s: string, signal?: AbortSignal) =>
  httpRequest<CatalogRow>(`/watch/catalog/${enc(s)}/observation`, { signal });
export const getWatchCatalog = () =>
  httpRequest<CatalogBoard>("/watch/catalog");
export const resolveCatalogCompany = (query: string) =>
  sendJson<CatalogCompany>("/watch/catalog/resolve", "POST", { query });
export const saveWatchCatalog = (
  catalog: CatalogBoard["catalog"],
  revision: number,
) => sendJson<CatalogBoard>("/watch/catalog", "PUT", { catalog, revision });
export const saveWatch = (input: WatchInput, ifAbsent = false) =>
  sendJson<WatchEntry>("/watch", "PUT", {
    ...input,
    ...(ifAbsent ? { ifAbsent: true } : {}),
  });
export const deleteWatch = (s: string) =>
  sendJson<{ ok: boolean }>(`/watch/${enc(s)}`, "DELETE");
export const setWatchPinned = (s: string, pinned: boolean) =>
  sendJson<WatchEntry>(`/watch/${enc(s)}/pin`, "PUT", { pinned });
export const saveWatchGrid = (s: string, plan: WatchGridPlan | null) =>
  sendJson<WatchBoard>(`/watch/${enc(s)}/grid`, "PUT", plan);
export const previewWatchGrid = (plan: WatchGridPlan, signal?: AbortSignal) =>
  sendJson<WatchGridProjection>("/watch/grid-preview", "POST", plan, signal);
export const readWatchAlerts = (s: string) =>
  sendJson<{ ok: boolean }>(`/watch/${enc(s)}/read`, "POST");
export const refreshWatch = () =>
  sendJson<WatchBoard>("/watch/refresh", "POST");
export const saveWatchRules = (rules: WatchRules, expectedRules: WatchRules) =>
  sendJson<WatchBoard>("/watch/rules", "PUT", { rules, expectedRules });
export type DividendCalendarScope = "all" | "favorites" | "public";
export type DividendPlanStage =
  | "preannounced"
  | "proposed"
  | "approved"
  | "scheduled"
  | "cancelled"
  | "no_distribution"
  | "unknown";
export interface DividendPlan {
  id: string;
  symbol: string;
  reportDate: string;
  announcedOn: string;
  stage: DividendPlanStage;
  sourceProgress: string;
  profile: string;
  cashPerTen: string | null;
  bonusPerTen: string | null;
  transferPerTen: string | null;
  recordDate: string | null;
  exDate: string | null;
  paymentDate: string | null;
  issues: ("invalid_dates" | "invalid_amount" | "unknown_progress")[];
  sources: string[];
}
export interface DividendCalendarCompany {
  symbol: string;
  name: string;
  personal: boolean;
}
export interface DividendCalendarEntry extends DividendCalendarCompany {
  plan: DividendPlan;
  fetchedAt: string | null;
}
export interface DividendCalendarBoard {
  start: string;
  end: string;
  asOf: string;
  scope: DividendCalendarScope;
  entries: DividendCalendarEntry[];
  coverage: (DividendCalendarCompany & {
    attemptedAt: string | null;
    fetchedAt: string | null;
    refreshFailed: boolean;
  })[];
}
function dividendCalendarQuery(scope: DividendCalendarScope, from: string) {
  return new URLSearchParams({ scope, ...(from ? { from } : {}) }).toString();
}
export const getDividendCalendar = (
  scope: DividendCalendarScope = "all",
  from = "",
) =>
  httpRequest<DividendCalendarBoard>(
    `/watch/dividend-calendar?${dividendCalendarQuery(scope, from)}`,
  );
