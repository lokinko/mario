import { httpRequest, sendJson } from "../lib/httpClient";
import type * as AiTypes from "../types/ai";
export type ServerModelCatalog = { models: string[]; defaultModel: string };
export type AccountModelCatalogInput = {
  provider: AiTypes.ModelProviderKind;
  baseUrl: string;
  apiKey?: string | null;
};
export type AccountModelCatalog = { models: string[] };
export type AntigravityModel = {
  model: string;
  displayName: string;
  isDefault: boolean;
};
export type AntigravityStatus = {
  available: boolean;
  defaultModel?: string | null;
  models: AntigravityModel[];
  error?: string | null;
};
export const getAntigravityStatus = () =>
  httpRequest<AntigravityStatus>("/model-config/antigravity");
export type BridgeMode = "chatgpt";
export type CodexBridgeStatus = {
  paired: boolean;
  online: boolean;
  model: string | null;
  models?: CodexModel[];
  mode?: BridgeMode | null;
  accountLabel?: string | null;
  authRequired?: boolean;
};
export type CodexModel = {
  model: string;
  displayName: string;
  description: string;
  isDefault: boolean;
};
export const getModelConfig = () =>
  httpRequest<AiTypes.ModelConfig>("/model-config");
export const getServerModels = () =>
  httpRequest<ServerModelCatalog>("/model-config/models");
export const fetchAccountModels = (input: AccountModelCatalogInput) =>
  sendJson<AccountModelCatalog>("/model-config/models", "POST", input);
export const saveModelConfig = (
  config: Omit<AiTypes.ModelConfig, "hasApiKey" | "serverModel"> & {
    apiKey?: string;
  },
) => sendJson<AiTypes.ModelConfig>("/model-config", "PUT", config);
export const testModelConnection = () =>
  sendJson<AiTypes.ModelConnectionTest>("/model-config/test", "POST");
export const deleteModelKey = () =>
  sendJson<AiTypes.ModelConfig>("/model-key", "DELETE");
export const getCodexBridgeStatus = () =>
  httpRequest<CodexBridgeStatus>("/codex-bridge");
export const pairCodexBridge = () =>
  sendJson<{ pairingCode: string; expiresInSeconds: number }>(
    "/codex-bridge",
    "POST",
  );
export const enableCodexBridge = () =>
  sendJson<AiTypes.ModelConfig>("/codex-bridge/enable", "POST");
export const revokeCodexBridge = () =>
  sendJson<{ ok: boolean }>("/codex-bridge", "DELETE");
export const startCodexBridgeOAuth = (newAccount = false) =>
  sendJson<{ url: string }>("/codex-bridge/oauth", "POST", { newAccount });
export const getAnalysisSettings = () =>
  httpRequest<AiTypes.AnalysisSettings>("/analysis-settings");
export const saveAnalysisSettings = (settings: AiTypes.AnalysisSettings) =>
  sendJson<AiTypes.AnalysisSettings>("/analysis-settings", "PUT", settings);
