import type {
  HoldingValuationEvidence,
  ResearchAttachment,
  ResearchEvidence,
} from "./user";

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

export interface AnalysisRequest {
  webSearch?: boolean;
  previousTurn?: PreviousTurn;
  question: string;
  workflow: "council";
  contextSelection: ContextSelection;
  previewRevision?: string;
}

export interface ContextSelection {
  includeProfile: boolean;
  includeHoldings: boolean;
  includeEvidence: boolean;
  includeMemory: boolean;
}

export interface AnalysisSettings {
  workflow: "council";
  webSearch: boolean;
  contextSelection: ContextSelection;
}

export interface ContextGroup {
  key: string;
  label: string;
  included: boolean;
  recordCount: number;
  sensitivity: string;
  description: string;
}

export interface AnalysisPreview {
  provider: ModelProviderKind;
  model: string;
  workflow: "council";
  groups: ContextGroup[];
  evidenceCandidates: ResearchEvidence[];
  payload: Record<string, unknown>;
  renderedContext?: string;
  payloadBytes: number;
  contextRevision: string;
  systemPolicy: string;
  localOnly: string[];
  generatedAt: string;
}

export interface AnalysisTransparency {
  provider: string;
  model: string;
  contextGroups: string[];
  payloadBytes: number;
  contextRevision: string;
  evidenceItemsUsed: number;
  citationsRequired: boolean;
  modelCalls: number;
  totalLatencyMs: number;
  inputTokens?: number | null;
  outputTokens?: number | null;
  structuredOutputValidated: boolean;
  outputRepairs: number;
  memoryNotesUsed?: number;
  externalDataUsed: boolean;
  apiKeySent: boolean;
}

export interface AnalysisResult {
  id: string;
  answer: string;
  stages: string[];
  transparency: AnalysisTransparency;
  workflowTrace: AnalysisWorkflowTrace;
  createdAt: string;
  disclaimer: string;
}

/** Unvalidated live text emitted while synthesizing or answering directly. */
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

export interface WebLead {
  title: string;
  url: string;
  summary: string;
}

export type ExecutionMode = "council" | "fast";

export interface RouteTrace {
  domain: string;
  domainLabel: string;
  executionMode: ExecutionMode;
  reason: string;
  companies?: string[];
}

export interface AnalysisWorkflowTrace {
  valuationEvidence?: HoldingValuationEvidence[];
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

export interface MemoryNote {
  id: string;
  kind: MemoryKind;
  origin: MemoryOrigin;
  statement: string;
  rationale: string;
  sourceAnalysisIds: string[];
  quote: string;
  active: boolean;
  createdAt: string;
  updatedAt: string;
}

export interface DreamSummary {
  analyses: number;
  added: number;
  updated: number;
  archived: number;
  rejected: string[];
}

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
  /** The first output a repair replaced, kept for audit. */
  rejectedOutput?: string | null;
}

export interface AnalysisEvidenceReference {
  attachments?: ResearchAttachment[];
  assetName?: string;
  evidenceType?: string;
  claim?: string;
  notes?: string;
  stance?: string;
  capturedAt?: string;
  id: string;
  title: string;
  publisher: string;
  sourceUrl: string;
  sourceTier: string;
  asOfDate: string;
}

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

export interface DailyReviewSource {
  label: string;
  url: string;
  publisher: string;
  publishedOn: string;
}

export interface DailyReviewFeedItem {
  id: string;
  runId: string;
  reviewDay: string;
  kind: DailyReviewItemKind;
  origin: DailyReviewItemOrigin;
  importance: DailyReviewImportance;
  title: string;
  summary: string;
  body: string;
  symbol?: string | null;
  assetName?: string | null;
  metrics: DailyReviewMetric[];
  sources: DailyReviewSource[];
  tags: string[];
  askPrompt: string;
  readAt?: string | null;
  createdAt: string;
}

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
