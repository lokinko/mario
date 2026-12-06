import { httpRequest, sendJson } from "../lib/httpClient";
import type * as AiTypes from "../types/ai";
export const getDailyReviewFeed = (
  query: AiTypes.DailyReviewFeedQuery = {},
) => {
  const p = new URLSearchParams();
  for (const [k, v] of Object.entries(query)) if (v) p.set(k, String(v));
  const qs = p.toString();
  return httpRequest<AiTypes.DailyReviewFeedResponse>(
    qs ? `/daily-review?${qs}` : "/daily-review",
  );
};
export const saveDailyReviewSettings = (
  settings: AiTypes.DailyReviewSettings,
) =>
  sendJson<AiTypes.DailyReviewSettings>(
    "/daily-review/settings",
    "PUT",
    settings,
  );
export const runDailyReviewNow = (reviewDay?: string) =>
  sendJson<AiTypes.DailyReviewRunResult>(
    "/daily-review/run",
    "POST",
    reviewDay ? { reviewDay } : {},
  );
export const markDailyReviewRead = (input: { id?: string; all?: boolean }) =>
  sendJson<AiTypes.DailyReviewReadResult>("/daily-review/read", "POST", input);
