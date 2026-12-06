import { httpRequest, sendJson } from "../lib/httpClient";
import type { MemoryNote, MemoryOverview } from "../types/ai";
const enc = encodeURIComponent;
export const getMemory = () => httpRequest<MemoryOverview>("/memory");
export const dreamMemory = () =>
  sendJson<MemoryOverview>("/memory/dream", "POST");
export const setMemoryStatus = (id: string, active: boolean) =>
  sendJson<MemoryNote>(`/memory/${enc(id)}/status`, "PUT", { active });
export const deleteMemory = (id: string) =>
  sendJson<void>(`/memory/${enc(id)}`, "DELETE");
