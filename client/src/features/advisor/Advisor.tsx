import * as Icons from "lucide-react";
import { useEffect, useRef, useState } from "react";
import * as AnalysisApi from "../../api/analysis";
import { dreamMemory, getMemory } from "../../api/memory";
import { getAnalysisSettings, saveAnalysisSettings } from "../../api/settings";
import {
  Act,
  Badge,
  Callout,
  DataStamp,
  Drawer,
  PageHeader,
} from "../../components/ui";
import { SERVER_DATA_UPDATED } from "../../lib/syncEvents";
import { useRequestGuard } from "../../lib/useRequestGuard";
import type * as AiTypes from "../../types/ai";
import { ContextPreview } from "./ContextPreview";
import { MemoryPanel } from "./MemoryPanel";
import { ModelReport } from "./ModelReport";
import { reportSources } from "./ReportSources";
type Turn = {
  question: string;
  result: AiTypes.AnalysisResult | AiTypes.StoredAnalysis;
};
const DEFAULT_SETTINGS: AiTypes.AnalysisSettings = {
  workflow: "council",
  webSearch: false,
  contextSelection: {
    includeProfile: true,
    includeHoldings: true,
    includeEvidence: true,
    includeMemory: true,
  },
};
const CONTEXT_ITEMS: { key: keyof AiTypes.ContextSelection; label: string }[] =
  [
    { key: "includeProfile", label: "财务档案" },
    { key: "includeHoldings", label: "当前持仓" },
    { key: "includeEvidence", label: "研究资料" },
    { key: "includeMemory", label: "长期记忆" },
  ];
const STARTERS = [
  "结合我当前持仓和现金，分析组合最主要的风险集中点。",
  "帮我复盘最近一笔交易，检查当时的判断依据和潜在盲点。",
  "结合我的研究资料，帮我梳理当前最值得优先跟踪的公司。",
];
const clip = (t: string, n: number) => [...t].slice(0, n).join("");
function previousTurn(
  turns: readonly Turn[] = [],
): AiTypes.PreviousTurn | undefined {
  const turn = turns.at(-1);
  if (!turn) return undefined;
  const frozen = turns[0].result.workflowTrace?.personalContext?.previousTurn,
    q = turn.question.trim(),
    prior = clip(q, 200);
  const earlier = [
    ...(frozen?.earlierQuestions ?? []),
    ...(frozen ? [frozen.question] : []),
    ...turns.slice(0, -1).map((x) => x.question),
  ]
    .map((x) => clip(x.trim(), 300))
    .filter((x) => x && x !== clip(q, 300) && x !== prior);
  const first = earlier[0],
    earlierQuestions = first
      ? [
          first,
          ...earlier
            .filter((x, i) => x !== first && earlier.lastIndexOf(x) === i)
            .slice(-4),
        ]
      : [];
  const report = turn.result.workflowTrace?.structuredReport,
    pending = report ? clip(report.question?.trim() ?? "", 200) : "";
  return {
    question: prior,
    answer: clip(report ? report.answer : turn.result.answer, 300),
    suggestions: (report ? report.suggestions.map((s) => s.action) : [])
      .slice(0, 3)
      .map((a) => clip(a, 100)),
    ...(earlierQuestions.length ? { earlierQuestions } : {}),
    ...(pending ? { pendingQuestion: pending } : {}),
  };
}
const FAST_STEPS: [string, RegExp][] = [
  ["准备资料", /准备|读取|资料|整理/],
  ["场景路由", /识别|路由|精简|检索|搜索|查找/],
  ["直接作答", /作答/],
  ["完成", /完成/],
];
const MOD_STEPS: [string, RegExp][] = [
  ["准备资料", /准备|读取|资料|整理/],
  ["研究", /研究|检索|搜索|查找|识别|路由/],
  ["分模块讨论", /模块/],
  ["策略汇总", /汇总|策略总监|裁决/],
  ["完成", /完成/],
];
function GenerationSteps({ stage }: { stage: string }) {
  const steps = /精简|直接作答/.test(stage) ? FAST_STEPS : MOD_STEPS,
    current = steps.reduce((acc, [, re], i) => (re.test(stage) ? i : acc), -1);
  return (
    <div role="status">
      <ol className="generation-steps" aria-label="生成进度">
        {steps.map(([label], i) => (
          <li key={label} aria-current={current === i ? "step" : undefined}>
            {i + 1} · {label}
          </li>
        ))}
      </ol>
      <small>{stage}</small>
    </div>
  );
}
const buildReq = (
  s: AiTypes.AnalysisSettings,
  m: AiTypes.ModelConfig,
  q: string,
  turns: readonly Turn[],
): AiTypes.AnalysisRequest => ({
  ...s,
  webSearch: s.webSearch && m.provider !== "openai-chat",
  question: q,
  previousTurn: previousTurn(turns),
});
const ageGroup = (iso: string) => {
  const now = new Date(),
    d = new Date(iso),
    start = new Date(now.getFullYear(), now.getMonth(), now.getDate()),
    week = new Date(start);
  week.setDate(week.getDate() - ((week.getDay() + 6) % 7));
  return d >= start ? "今天" : d >= week ? "本周" : "更早";
};
const relTime = (iso: string) => {
  const m = Math.max(
    0,
    Math.floor((Date.now() - new Date(iso).getTime()) / 60000),
  );
  return m < 1
    ? "刚刚"
    : m < 60
      ? `${m} 分钟前`
      : m < 1440
        ? `${Math.floor(m / 60)} 小时前`
        : `${Math.floor(m / 1440)} 天前`;
};
export function Advisor({
  model,
  active = true,
  onOpenSettings,
  pendingQuestion,
  onQuestionAccepted,
}: {
  model: AiTypes.ModelConfig;
  active?: boolean;
  onOpenSettings: () => void;
  pendingQuestion?: { id: number; question: string };
  onQuestionAccepted?: (id: number) => void;
}) {
  const historyReq = useRequestGuard(),
    analysisReq = useRequestGuard(),
    previewReq = useRequestGuard(),
    [question, setQuestion] = useState(""),
    latestRef = useRef<HTMLElement>(null),
    inputRef = useRef<HTMLTextAreaElement>(null),
    sendingRef = useRef(false),
    streamRef = useRef<AbortController | null>(null),
    dreamRef = useRef<Promise<void> | null>(null),
    handledId = useRef<number | null>(null),
    [draft, setDraft] = useState<{
      question: string;
      kind?: string;
      answer: string;
    } | null>(null),
    [dreaming, setDreaming] = useState(false),
    [dreamError, setDreamError] = useState(""),
    [memoryOpen, setMemoryOpen] = useState(false),
    [stage, setStage] = useState(""),
    [turns, setTurns] = useState<Turn[]>([]),
    [running, setRunning] = useState(false),
    [stopped, setStopped] = useState(false),
    [error, setError] = useState(""),
    [history, setHistory] = useState<AiTypes.AnalysisHistoryItem[]>([]),
    [historyBusy, setHistoryBusy] = useState(""),
    [historyError, setHistoryError] = useState(""),
    [historyOpen, setHistoryOpen] = useState(false),
    [queued, setQueued] = useState<string | null>(null),
    [settings, setSettings] =
      useState<AiTypes.AnalysisSettings>(DEFAULT_SETTINGS),
    [settingsSaving, setSettingsSaving] = useState(false),
    [previewOpen, setPreviewOpen] = useState(false),
    [preview, setPreview] = useState<AiTypes.AnalysisPreview>(),
    [previewError, setPreviewError] = useState(""),
    [previewBusy, setPreviewBusy] = useState(false),
    [previewPrevCount, setPreviewPrevCount] = useState(0),
    webSearchOk = model.provider !== "openai-chat";
  useEffect(() => () => streamRef.current?.abort(), []);
  useEffect(() => {
    let mounted = true;
    const sync = () => {
      void getAnalysisSettings()
        .then((s) => mounted && setSettings(s))
        .catch(() => {});
      void AnalysisApi.getAnalysisHistory()
        .then((items) => mounted && (setHistory(items), setHistoryError("")))
        .catch((e) => mounted && setHistoryError(String(e)));
    };
    sync();
    window.addEventListener(SERVER_DATA_UPDATED, sync);
    return () => (
      (mounted = false),
      window.removeEventListener(SERVER_DATA_UPDATED, sync)
    );
  }, []);
  const dream = () => {
    if (dreamRef.current) return dreamRef.current;
    setDreaming(true);
    setDreamError("");
    return (dreamRef.current = dreamMemory()
      .then(() => undefined)
      .catch((e) => setDreamError(String(e)))
      .finally(() => ((dreamRef.current = null), setDreaming(false))));
  };
  const loadQuestion = (text: string) => {
    historyReq.invalidate();
    setHistoryBusy("");
    setHistoryError("");
    setQuestion(text);
    setTurns([]);
    setDraft(null);
    setStopped(false);
    setError("");
    setQueued(null);
  };
  useEffect(() => {
    if (!active || !pendingQuestion || handledId.current === pendingQuestion.id)
      return;
    handledId.current = pendingQuestion.id;
    if (running) setQueued(pendingQuestion.question);
    else loadQuestion(pendingQuestion.question);
    onQuestionAccepted?.(pendingQuestion.id);
  }, [active, running, pendingQuestion, onQuestionAccepted, historyReq]);
  useEffect(() => {
    if (active && (turns.length || draft))
      latestRef.current?.scrollIntoView?.({
        behavior: "smooth",
        block: "start",
      });
  }, [turns.length, Boolean(draft), active]);
  useEffect(() => {
    const el = inputRef.current;
    if (el) {
      el.style.height = "auto";
      el.style.height = `${Math.min(192, Math.max(72, el.scrollHeight))}px`;
    }
  }, [question]);
  const send = async () => {
    if (
      !question.trim() ||
      sendingRef.current ||
      historyBusy ||
      !model.hasApiKey
    )
      return;
    sendingRef.current = true;
    const ok = analysisReq.begin(),
      message = question.trim(),
      controller = new AbortController();
    setRunning(true);
    setStopped(false);
    setError("");
    setDraft({ question: message, answer: "" });
    streamRef.current = controller;
    try {
      if (dreamRef.current) {
        setStage("正在整理长期记忆…");
        await dreamRef.current;
        if (!ok()) return;
      }
      setStage("正在准备资料…");
      const fresh = await getAnalysisSettings();
      if (!ok()) return;
      setSettings(fresh);
      const req = buildReq(fresh, model, message, turns),
        pv = await AnalysisApi.previewAnalysis(req);
      if (!ok()) return;
      const result = await AnalysisApi.runAnalysis(
        { ...req, previewRevision: pv.contextRevision },
        (u) => {
          if (!ok()) return;
          if (u.type === "draft")
            setDraft({ question: message, kind: u.proposal, answer: u.answer });
          else setStage(u.message);
        },
        controller.signal,
      );
      if (!ok()) return;
      setTurns((c) => [...c, { question: message, result }]);
      setQuestion("");
      setDraft(null);
      void AnalysisApi.getAnalysisHistory()
        .then((items) => ok() && (setHistory(items), setHistoryError("")))
        .catch((e) => ok() && setHistoryError(String(e)));
      void getMemory()
        .then((m) => m.dreamDue && void dream())
        .catch((e) => setDreamError(String(e)));
    } catch (e) {
      if (ok()) setError(String(e));
    } finally {
      if (streamRef.current === controller) {
        sendingRef.current = false;
        streamRef.current = null;
        if (ok()) setRunning(false);
      }
    }
  };
  const stop = () => {
    const c = streamRef.current;
    if (!c) return;
    analysisReq.invalidate();
    streamRef.current = null;
    sendingRef.current = false;
    c.abort();
    setRunning(false);
    setStopped(true);
    setError("");
  };
  const openHistory = async (id: string) => {
    if (sendingRef.current) return;
    const ok = historyReq.begin();
    setHistoryBusy(id);
    setHistoryError("");
    try {
      const item = await AnalysisApi.getAnalysis(id);
      if (!ok()) return;
      setTurns([{ question: item.question, result: item }]);
      setDraft(null);
      setStopped(false);
      setError("");
    } catch (e) {
      if (ok()) setHistoryError(String(e));
    } finally {
      if (ok()) setHistoryBusy("");
    }
  };
  const loadPreviewFor = async (s: AiTypes.AnalysisSettings) => {
    const ok = previewReq.begin();
    setPreviewBusy(true);
    setPreviewError("");
    try {
      const req = buildReq(
        s,
        model,
        question.trim() || "查看将使用的资料",
        turns,
      );
      setPreviewPrevCount(
        req.previousTurn
          ? 1 + (req.previousTurn.earlierQuestions?.length ?? 0)
          : 0,
      );
      const next = await AnalysisApi.previewAnalysis(req);
      if (ok()) setPreview(next);
    } catch (e) {
      if (ok()) setPreviewError(String(e));
    } finally {
      if (ok()) setPreviewBusy(false);
    }
  };
  const updateSettings = async (optimistic: AiTypes.AnalysisSettings) => {
    if (settingsSaving || running) return;
    const prev = settings;
    setSettings(optimistic);
    setSettingsSaving(true);
    setPreviewError("");
    try {
      const saved = await saveAnalysisSettings(optimistic);
      setSettings(saved);
      if (previewOpen) await loadPreviewFor(saved);
    } catch (e) {
      setSettings(prev);
      (previewOpen ? setPreviewError : setError)(String(e));
    } finally {
      setSettingsSaving(false);
    }
  };
  const includedCount = CONTEXT_ITEMS.filter(
    (i) => settings.contextSelection[i.key],
  ).length;
  return (
    <div className="page conversation-page">
      <PageHeader
        title="问答"
        action={
          <>
            <Act
              c="secondary history-toggle"
              aria-expanded={historyOpen}
              on={() => setHistoryOpen((v) => !v)}
            >
              {historyOpen ? "收起历史" : "历史对话"}
            </Act>
            <Act c="secondary" on={() => setMemoryOpen(true)}>
              {dreaming && <Icons.LoaderCircle size={14} className="spin" />}
              长期记忆
            </Act>
            <Act
              c="secondary"
              d={running}
              on={() =>
                !sendingRef.current &&
                (loadQuestion(""), inputRef.current?.focus())
              }
            >
              新对话
            </Act>
          </>
        }
      />
      <div className="chat-workspace">
        <section
          className={`chat-history${historyOpen ? " is-open" : ""}`}
          aria-label="历史对话"
        >
          <h2>历史对话</h2>
          {!history.length && !historyError && (
            <p className="empty">暂无历史对话</p>
          )}
          <div className="chat-history-list">
            {history.map((item, i) => (
              <div key={item.id} className="chat-history-item">
                {(i === 0 ||
                  ageGroup(history[i - 1].createdAt) !==
                    ageGroup(item.createdAt)) && (
                  <h3>{ageGroup(item.createdAt)}</h3>
                )}
                <Act
                  c={turns.some((t) => t.result.id === item.id) ? "active" : ""}
                  d={running || Boolean(historyBusy)}
                  on={() => (setHistoryOpen(false), void openHistory(item.id))}
                >
                  <strong>{item.question}</strong>
                  <time
                    dateTime={item.createdAt}
                    title={new Date(item.createdAt).toLocaleString("zh-CN")}
                  >
                    {relTime(item.createdAt)}
                  </time>
                  {historyBusy === item.id ? (
                    <Icons.LoaderCircle size={14} className="spin" />
                  ) : (
                    <Icons.ChevronRight size={14} />
                  )}
                </Act>
              </div>
            ))}
          </div>
        </section>
        <div className="chat-main">
          {!turns.length && !draft && !running && (
            <section className="conversation-welcome" aria-label="开始问答">
              <div className="conversation-starters">
                {STARTERS.map((p) => (
                  <Act
                    key={p}
                    label={p}
                    d={Boolean(historyBusy)}
                    on={() => (setQuestion(p), inputRef.current?.focus())}
                  >
                    {p}
                  </Act>
                ))}
              </div>
            </section>
          )}
          <div className="conversation-turns" aria-label="当前对话">
            {turns.map((turn, i) => {
              const srcCount = reportSources(turn.result.workflowTrace).sources
                .length;
              return (
                <article
                  className="conversation-turn"
                  key={turn.result.id}
                  ref={i === turns.length - 1 ? latestRef : undefined}
                >
                  <div className="user-question">
                    <span>你</span>
                    <p>{turn.question}</p>
                  </div>
                  <div className="assistant-answer">
                    <div className="answer-author">
                      mario ·{" "}
                      <DataStamp
                        date={new Date(turn.result.createdAt).toLocaleString(
                          "zh-CN",
                        )}
                      />
                      {srcCount > 0 && <span> · 引用 {srcCount} 条来源</span>}
                    </div>
                    <ModelReport
                      answer={turn.result.answer}
                      trace={turn.result.workflowTrace}
                    />
                  </div>
                </article>
              );
            })}
            {draft && (
              <article className="conversation-turn" ref={latestRef}>
                <div className="user-question">
                  <span>你</span>
                  <p>{draft.question}</p>
                </div>
                <div className="assistant-answer" aria-busy={running}>
                  <span className="answer-author">
                    mario ·{" "}
                    {running
                      ? "正在生成，内容尚待校验"
                      : stopped
                        ? "已停止生成"
                        : "回复未完成"}
                    <Badge tone="warning">未校验</Badge>
                  </span>
                  {running && <GenerationSteps stage={stage} />}
                  {draft.answer ? (
                    <section
                      className="stream-draft"
                      aria-label={
                        draft.kind === "DIRECT" ? "回复草稿" : "策略汇总草稿"
                      }
                    >
                      <h3>
                        {draft.kind === "DIRECT"
                          ? "回复草稿"
                          : "策略汇总 · 草稿"}
                      </h3>
                      <ModelReport answer={draft.answer} />
                    </section>
                  ) : (
                    <ModelReport
                      answer={
                        running
                          ? stage
                          : stopped
                            ? "已停止生成。"
                            : "未收到完整回复，请重试。"
                      }
                    />
                  )}
                </div>
              </article>
            )}
          </div>
          {!model.hasApiKey && (
            <Callout
              tone="info"
              action={
                <Act c="text-button" on={onOpenSettings}>
                  前往设置
                </Act>
              }
            >
              连接模型后即可开始问答。
            </Callout>
          )}
          {queued && (
            <Callout
              tone="info"
              onClose={() => setQueued(null)}
              action={
                <Act
                  c="text-button"
                  d={running}
                  on={() => (loadQuestion(queued), inputRef.current?.focus())}
                >
                  {running ? "等待当前生成完成…" : "载入新问题"}
                </Act>
              }
            >
              已暂存来自其他页面的研究问题。
            </Callout>
          )}
          {error && <Callout tone="danger">{error}</Callout>}
          {historyError && <Callout tone="danger">{historyError}</Callout>}
          <form
            className="panel conversation-composer"
            onSubmit={(e) => (e.preventDefault(), void send())}
          >
            <label className="question-box">
              <span className="sr-only">输入问题</span>
              <textarea
                disabled={running || Boolean(historyBusy)}
                ref={inputRef}
                value={question}
                placeholder={turns.length ? "继续追问…" : "输入你的问题…"}
                onChange={(e) => setQuestion(e.target.value)}
                onKeyDown={(e) =>
                  e.key === "Enter" &&
                  (e.metaKey || e.ctrlKey) &&
                  !e.nativeEvent.isComposing &&
                  (e.preventDefault(), void send())
                }
              />
            </label>
            <div className="composer-footer">
              <div className="composer-controls" data-presentation="true">
                <Act
                  role="switch"
                  aria-checked={webSearchOk && settings.webSearch}
                  c={`composer-chip ${webSearchOk && settings.webSearch ? "active" : ""}`}
                  d={
                    !webSearchOk ||
                    running ||
                    Boolean(historyBusy) ||
                    settingsSaving
                  }
                  title={
                    webSearchOk
                      ? "允许模型联网核查最新公开信息"
                      : "当前模型接口不支持联网搜索"
                  }
                  on={() =>
                    void updateSettings({
                      ...settings,
                      webSearch: !settings.webSearch,
                    })
                  }
                >
                  <Icons.Globe size={14} aria-hidden="true" />
                  联网搜索
                </Act>
                <Act
                  c="composer-chip"
                  d={running || Boolean(historyBusy)}
                  on={async () => {
                    setPreviewOpen(true);
                    setPreview(undefined);
                    const ok = previewReq.begin();
                    setPreviewBusy(true);
                    setPreviewError("");
                    try {
                      const s = await getAnalysisSettings();
                      if (!ok()) return;
                      setSettings(s);
                      await loadPreviewFor(s);
                    } catch (e) {
                      if (ok())
                        (setPreviewError(String(e)), setPreviewBusy(false));
                    }
                  }}
                >
                  <Icons.SlidersHorizontal size={14} aria-hidden="true" />
                  上下文资料（{includedCount}/{CONTEXT_ITEMS.length}）
                </Act>
              </div>
              <span className="composer-status" role="status">
                {running
                  ? stage
                  : stopped
                    ? "已停止，已显示的内容尚未完成"
                    : "Ctrl / ⌘ + Enter 发送"}
              </span>
              {running ? (
                <Act c="secondary danger-text" on={stop}>
                  <Icons.Square size={17} />
                  停止生成
                </Act>
              ) : (
                <Act
                  c="primary"
                  submit
                  d={
                    Boolean(historyBusy) || !question.trim() || !model.hasApiKey
                  }
                >
                  <Icons.Send size={17} />
                  发送
                </Act>
              )}
            </div>
          </form>
        </div>
      </div>
      {memoryOpen && (
        <Drawer title="长期记忆" onClose={() => setMemoryOpen(false)}>
          <MemoryPanel
            dreaming={dreaming}
            dreamError={dreamError}
            onDream={() => void dream()}
            onOpenAnalysis={(id) =>
              !sendingRef.current &&
              (setMemoryOpen(false), void openHistory(id))
            }
          />
        </Drawer>
      )}
      {previewOpen && (
        <Drawer
          title="上下文资料与发送预览"
          size="wide"
          busy={previewBusy || settingsSaving}
          onClose={() => (previewReq.invalidate(), setPreviewOpen(false))}
        >
          <section
            className="context-scope-bar"
            aria-label="发送给模型的资料范围"
            data-presentation="true"
          >
            {CONTEXT_ITEMS.map((item) => (
              <label key={item.key} className="context-scope-toggle">
                <input
                  type="checkbox"
                  checked={settings.contextSelection[item.key]}
                  disabled={settingsSaving || running}
                  onChange={(e) =>
                    void updateSettings({
                      ...settings,
                      contextSelection: {
                        ...settings.contextSelection,
                        [item.key]: e.target.checked,
                      },
                    })
                  }
                />
                <span>{item.label}</span>
              </label>
            ))}
            <label
              className="context-scope-toggle"
              title={webSearchOk ? undefined : "当前模型接口不支持联网搜索"}
            >
              <input
                type="checkbox"
                checked={webSearchOk && settings.webSearch}
                disabled={!webSearchOk || settingsSaving || running}
                onChange={(e) =>
                  void updateSettings({
                    ...settings,
                    webSearch: e.target.checked,
                  })
                }
              />
              <span>联网搜索</span>
            </label>
          </section>
          {previewBusy && <p role="status">正在读取预览…</p>}
          {previewError && <Callout tone="danger">{previewError}</Callout>}
          {preview && (
            <ContextPreview
              preview={preview}
              previousQuestionCount={previewPrevCount}
            />
          )}
        </Drawer>
      )}
    </div>
  );
}
