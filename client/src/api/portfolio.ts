import { financialRequest } from "./portfolio/financialRequest";
import { httpRequest, sendJson } from "../lib/httpClient";
import type * as U from "../types/user";
import { currentSession } from "../lib/webSession";
const enc = encodeURIComponent;
const fin = (path: string, method: string, body: unknown) =>
  financialRequest(path, { method, body: JSON.stringify(body) });
export interface AllocationSlice {
  label: string;
  value: string;
  pct: string;
}
export interface Allocation {
  baseCurrency: string;
  byClass: AllocationSlice[];
  byIndustry: AllocationSlice[];
  missing: number;
}
export interface DividendIncome {
  baseCurrency: string;
  since: string;
  value: string;
  assetsPct: string | null;
  missing: string[];
}
export const getSnapshot = () => httpRequest<U.Snapshot>("/snapshot");
export const getAllocation = () =>
  httpRequest<Allocation>("/portfolio/allocation");
export const getDividendIncome = () =>
  httpRequest<DividendIncome>("/portfolio/dividends");
export const updateOptionPrice = (
  id: string,
  input: {
    requestId: string;
    expectedRevision: string;
    price: string;
    observedOn: string;
  },
) => fin(`/holdings/${enc(id)}/option-price`, "PUT", input);
export const getFinancialHistory = (id: string) =>
  httpRequest<{
    records: {
      id: string;
      kind: string;
      before: string;
      after: string;
      cashDelta: string;
      operationId: string;
      reason: string;
      createdAt: string;
    }[];
    quarantine: { payload: string; reason: string; createdAt: string } | null;
  }>(`/holdings/${enc(id)}/financial-history`);
export const confirmCorporateAction = (
  id: string,
  expectedRevision: string,
  reason: string,
  mode: "confirm" | "reject" | "revert" = "confirm",
) =>
  fin(`/corporate-actions/${enc(id)}/${mode}`, "POST", {
    expectedRevision,
    reason,
  });
export const declareCorporateAction = (
  id: string,
  input: {
    requestId: string;
    expectedRevision: string;
    split: { effectiveOn: string; numerator: string; denominator: string };
    reason: string;
  },
) => fin(`/holdings/${enc(id)}/corporate-actions`, "POST", input);
export const refreshSecurityPrices = () =>
  sendJson<{ snapshot: U.Snapshot; updatedCount: number; errors: string[] }>(
    "/market-data/security/refresh",
    "POST",
  );
export const saveProfile = (profile: U.FinancialProfile) =>
  sendJson<U.Snapshot>("/profile", "PUT", profile);
export const saveHolding = (holding: Omit<U.Holding, "id">) =>
  sendJson<U.Snapshot>("/holdings", "POST", holding);
export const updateHolding = (id: string, holding: Omit<U.Holding, "id">) =>
  sendJson<U.Snapshot>(`/holdings/${enc(id)}`, "PUT", holding);
export const deleteHolding = (id: string, expectedRevision: string) =>
  fin(`/holdings/${enc(id)}`, "DELETE", { expectedRevision });
export const saveHoldingTrade = (input: U.HoldingTradeInput) =>
  fin("/holding-trades", "POST", input);
export const updateHoldingTrade = (
  id: string,
  input: U.HoldingTradeUpdateInput,
) => fin(`/holding-trades/${enc(id)}`, "PUT", input);
export const deleteHoldingTrade = (
  id: string,
  input: U.HoldingTradeDeleteInput,
) => fin(`/holding-trades/${enc(id)}`, "DELETE", input);
export const ensureDailyAssets = (timezone: string) =>
  sendJson<U.DailyHistory>("/daily-assets/ensure", "POST", { timezone });
export const getDailyAssets = (
  query: { from?: string; to?: string; before?: string; limit?: number } = {},
) => {
  const params = new URLSearchParams();
  for (const [k, v] of Object.entries(query))
    if (v != null) params.set(k, String(v));
  return httpRequest<U.DailyHistory>(`/daily-assets?${params}`);
};
export const updateHoldingAmount = (
  id: string,
  amount: number | string,
  expectedRevision: string,
  requestId: string,
) => {
  const s = currentSession();
  return s.enqueue(() =>
    financialRequest(
      `/holdings/${enc(id)}/amount`,
      {
        method: "PUT",
        body: JSON.stringify({ amount, expectedRevision, requestId }),
      },
      { token: s.token, baseUrl: s.baseUrl },
    ),
  );
};
export const getFxSettings = () => httpRequest<U.FxBook>("/fx-settings");
export const refreshFxSettings = () =>
  sendJson<U.FxBook>("/fx-settings/refresh", "POST");
export const setFxOverride = (currency: string, rate: number | string | null) =>
  sendJson<U.FxBook>("/fx-settings", "PUT", {
    currency,
    rate: rate == null ? null : Number(rate),
    ...(typeof rate === "string" ? { exactRate: rate } : {}),
  });
