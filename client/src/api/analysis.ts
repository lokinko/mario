import { httpRequest, httpStreamRequest, sendJson } from "../lib/httpClient";
import type * as AiTypes from "../types/ai";
export function runAnalysis(
  request: AiTypes.AnalysisRequest,
  onUpdate?: (update: AiTypes.AnalysisUpdate) => void,
  signal?: AbortSignal,
): Promise<AiTypes.AnalysisResult> {
  if (!onUpdate)
    return sendJson<AiTypes.AnalysisResult>("/analysis", "POST", request);
  return httpStreamRequest<AiTypes.AnalysisResult>(
    "/analysis/stream",
    { method: "POST", body: JSON.stringify(request), signal },
    (ev) => {
      const u =
        ev && typeof ev === "object" ? (ev as Record<string, unknown>) : null;
      if (!u) throw new Error("流式回复格式无效");
      if (
        u.type === "draft" &&
        typeof u.proposal === "string" &&
        typeof u.answer === "string"
      )
        onUpdate({ type: "draft", proposal: u.proposal, answer: u.answer });
      else if (u.type === "status" && typeof u.message === "string")
        onUpdate({ type: "status", message: u.message });
      else if (u.type === "error" && typeof u.message === "string")
        throw new Error(u.message);
      else if (
        u.type === "complete" &&
        u.result &&
        typeof u.result === "object"
      ) {
        const r = u.result as AiTypes.AnalysisResult;
        if (typeof r.id !== "string" || typeof r.answer !== "string")
          throw new Error("完整回复格式无效");
        return r;
      } else throw new Error("流式回复格式无效");
      return undefined;
    },
  );
}
export const getAnalysisHistory = () =>
  httpRequest<AiTypes.AnalysisHistoryItem[]>("/analyses");
export const getAnalysis = (id: string) =>
  httpRequest<AiTypes.StoredAnalysis>(`/analyses/${encodeURIComponent(id)}`);
export const previewAnalysis = (request: AiTypes.AnalysisRequest) =>
  sendJson<AiTypes.AnalysisPreview>("/analysis/preview", "POST", request);
