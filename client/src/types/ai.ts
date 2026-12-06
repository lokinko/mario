import type * as U from "./user";
export type ModelProviderKind =
  | "openai-responses"
  | "openai-chat"
  | "anthropic"
  | "codex-bridge"
  | "antigravity";
export interface ModelConfig {
  provider: ModelProviderKind;
  baseUrl: string;
  model: string;
  hasApiKey: boolean;
  source?: "account" | "server";
  serverModel?: string;
}
export interface ModelConnectionTest {
  ok: boolean;
  model: string;
  latencyMs: number;
}
export interface PreviousTurn {
  question: string;
  answer: string;
  suggestions: string[];
  earlierQuestions?: string[];
  pendingQuestion?: string;
}
export type ContextSelection = Record<
  "includeProfile" | "includeHoldings" | "includeEvidence" | "includeMemory",
  boolean
>;
export interface AnalysisRequest {
  webSearch?: boolean;
  previousTurn?: PreviousTurn;
  question: string;
  workflow: "council";
  contextSelection: ContextSelection;
  previewRevision?: string;
}
export interface AnalysisSettings {
  workflow: "council";
  webSearch: boolean;
  contextSelection: ContextSelection;
}
export type ContextGroup = Record<
  "key" | "label" | "sensitivity" | "description",
  string
> & { included: boolean; recordCount: number };
export type AnalysisPreview = Record<
  "model" | "contextRevision" | "systemPolicy" | "generatedAt",
  string
> & {
  provider: ModelProviderKind;
  workflow: "council";
  groups: ContextGroup[];
  evidenceCandidates: U.ResearchEvidence[];
  payload: Record<string, unknown>;
  renderedContext?: string;
  payloadBytes: number;
  localOnly: string[];
};
export type AnalysisTransparency = Record<
  "provider" | "model" | "contextRevision",
  string
> &
  Record<
    | "payloadBytes"
    | "evidenceItemsUsed"
    | "modelCalls"
    | "totalLatencyMs"
    | "outputRepairs",
    number
  > &
  Record<
    | "citationsRequired"
    | "structuredOutputValidated"
    | "externalDataUsed"
    | "apiKeySent",
    boolean
  > & {
    contextGroups: string[];
    inputTokens?: number | null;
    outputTokens?: number | null;
    memoryNotesUsed?: number;
  };
export interface AnalysisResult {
  id: string;
  answer: string;
  stages: string[];
  transparency: AnalysisTransparency;
  workflowTrace: AnalysisWorkflowTrace;
  createdAt: string;
  disclaimer: string;
}
export type AnalysisUpdate =
  | { type: "draft"; proposal: string; answer: string }
  | { type: "status"; message: string };
export type AnalysisEvent =
  | AnalysisUpdate
  | { type: "complete"; result: AnalysisResult }
  | { type: "error"; message: string };
export interface AnalysisHistoryItem {
  id: string;
  question: string;
  createdAt: string;
  transparency?: AnalysisTransparency;
  workflowVersion?: string;
  verdict?: string;
}
export interface StoredAnalysis {
  id: string;
  question: string;
  answer: string;
  createdAt: string;
  transparency?: AnalysisTransparency;
  workflowTrace?: AnalysisWorkflowTrace;
}
export type WebLead = Record<"title" | "url" | "summary", string>;
export type ExecutionMode = "council" | "fast";
export type RouteTrace = Record<"domain" | "domainLabel" | "reason", string> & {
  executionMode: ExecutionMode;
  companies?: string[];
};
export interface AnalysisWorkflowTrace {
  valuationEvidence?: U.HoldingValuationEvidence[];
  webSearch?: {
    status: "completed" | "incomplete" | "failed" | string;
    searchCalls: number;
    warnings: string[];
    leads?: WebLead[];
  } | null;
  personalContext?: {
    question?: string;
    facts?: Record<string, unknown>;
    previousTurn?: Pick<PreviousTurn, "question" | "earlierQuestions"> &
      Partial<Omit<PreviousTurn, "question" | "earlierQuestions">>;
    discussionGuide?: unknown;
  } | null;
  version: string;
  calls: ModelCallTrace[];
  structuredReport?: StructuredAnalysis | null;
  outputValidation?: OutputValidationTrace | null;
  evidenceCatalog: AnalysisEvidenceReference[];
  route?: RouteTrace | null;
  research?: ResearchTrace | null;
  modules?: ModuleTrace[];
  synthesis?: SynthesisTrace | null;
}
export interface ResearchTrace {
  brief?: {
    findings: AnalysisClaim[];
    counterpoints: string[];
    unknowns: string[];
    checks: {
      index: number;
      status: "covered" | "not_applicable" | "missing_source";
      note: string;
    }[];
  } | null;
  validation?: OutputValidationTrace | null;
  failure?: string | null;
}
export interface ModuleAnalysis {
  stance: string;
  summary: string;
  keyPoints: string[];
  triggers: string[];
  dataGaps?: string[];
  facts?: AnalysisClaim[];
}
export interface ModuleTrace {
  id: string;
  module: string;
  label: string;
  analysis?: ModuleAnalysis | null;
  validation?: OutputValidationTrace | null;
  failure?: string | null;
}
export interface SynthesisTrace {
  status: "completed" | "degraded" | string;
  modulesUsed: number;
  modulesTotal: number;
  validation?: OutputValidationTrace | null;
}
export type MemoryKind = "preference" | "viewpoint" | "context";
export type MemoryOrigin = "userStated" | "modelInferred";
export type MemoryNote = Record<
  "id" | "statement" | "rationale" | "quote" | "createdAt" | "updatedAt",
  string
> & {
  kind: MemoryKind;
  origin: MemoryOrigin;
  sourceAnalysisIds: string[];
  active: boolean;
};
export type DreamSummary = Record<
  "analyses" | "added" | "updated" | "archived",
  number
> & { rejected: string[] };
export interface MemoryOverview {
  items: MemoryNote[];
  dream: {
    dreamedThrough?: string | null;
    lastRunAt?: string | null;
    lastResult?: DreamSummary | null;
  };
  pendingAnalyses: number;
  dreamDue: boolean;
  enabled: boolean;
}
export interface StructuredAnalysis {
  answer: string;
  suggestions: AnalysisSuggestion[];
  facts: AnalysisClaim[];
  question: string | null;
}
export interface AnalysisSuggestion {
  action: string;
  why: string;
  factIndices: number[];
  unlessWhen: string;
}
export interface AnalysisClaim {
  statement: string;
  basis: "user_data" | "research_evidence";
  evidenceIds: string[];
  sourceRefs?: string[];
}
export interface OutputValidationTrace {
  status: "valid" | "repaired" | "failed";
  attempts: number;
  errors: string[];
  rejectedOutput?: string | null;
}
export type AnalysisEvidenceReference = Record<
  "id" | "title" | "publisher" | "sourceUrl" | "sourceTier" | "asOfDate",
  string
> &
  Partial<
    Record<
      | "assetName"
      | "evidenceType"
      | "claim"
      | "notes"
      | "stance"
      | "capturedAt",
      string
    >
  > & { attachments?: U.ResearchAttachment[] };
export interface ModelCallTrace {
  stage: string;
  label: string;
  latencyMs: number;
  inputTokens?: number | null;
  outputTokens?: number | null;
}
export type DailyReviewScope = "holdingsAndWatch" | "holdingsOnly";
export interface DailyReviewSettings {
  enabled: boolean;
  scheduleTime: string;
  scope: DailyReviewScope;
  webSearch: boolean;
}
export type DailyReviewTrigger = "scheduled" | "manual";
export type DailyReviewRunStatus = "completed" | "degraded" | "failed";
export type DailyReviewAiStatus =
  "completed" | "skippedNoModel" | "failed" | "empty";
export type DailyReviewItemKind =
  | "portfolioSummary"
  | "holdingMove"
  | "officialAnnouncement"
  | "dividendUpdate"
  | "watchSignal"
  | "aiInsight"
  | "externalClue";
export type DailyReviewItemOrigin =
  "deterministicFact" | "officialFiling" | "aiReview" | "webClue";
export type DailyReviewImportance = "high" | "medium" | "normal";
export type MetricTone = "positive" | "negative" | "neutral";
export interface DailyReviewMetric {
  label: string;
  value: string;
  tone: MetricTone;
  sensitive: boolean;
}
export type DailyReviewSource = Record<
  "label" | "url" | "publisher" | "publishedOn",
  string
>;
export type DailyReviewFeedItem = Record<
  | "id"
  | "runId"
  | "reviewDay"
  | "title"
  | "summary"
  | "body"
  | "askPrompt"
  | "createdAt",
  string
> & {
  kind: DailyReviewItemKind;
  origin: DailyReviewItemOrigin;
  importance: DailyReviewImportance;
  symbol?: string | null;
  assetName?: string | null;
  metrics: DailyReviewMetric[];
  sources: DailyReviewSource[];
  tags: string[];
  readAt?: string | null;
};
export interface DailyReviewRun {
  id: string;
  reviewDay: string;
  trigger: DailyReviewTrigger;
  status: DailyReviewRunStatus;
  aiStatus: DailyReviewAiStatus;
  aiModel?: string | null;
  degradedReason?: string | null;
  itemCount: number;
  announcementCount: number;
  createdAt: string;
}
export interface DailyReviewFeedQuery {
  day?: string;
  kind?: DailyReviewItemKind | "";
  symbol?: string;
  unreadOnly?: boolean;
  before?: string;
  limit?: number;
}
export interface DailyReviewFeedResponse {
  settings: DailyReviewSettings;
  timezone: string;
  latestReviewDay?: string | null;
  unreadCount: number;
  runs: DailyReviewRun[];
  items: DailyReviewFeedItem[];
  hasMore: boolean;
  nextBefore?: string | null;
}
export interface DailyReviewRunResult {
  run: DailyReviewRun;
  feed: DailyReviewFeedResponse;
}
export interface DailyReviewReadResult {
  ok: boolean;
  unreadCount: number;
}
