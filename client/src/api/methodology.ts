import { httpRequest, sendJson } from "../lib/httpClient";
import type { InvestmentMethodology } from "../types/user";
export const getInvestmentMethodology = () =>
  httpRequest<InvestmentMethodology>("/investment-methodology");
export const saveInvestmentMethodology = (prompt: string) =>
  sendJson<InvestmentMethodology>("/investment-methodology", "PUT", { prompt });
