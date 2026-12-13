import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import * as Icons from "lucide-react";
import * as DailyReviewApi from "../../api/dailyReview";
import {
  Act,
  Badge,
  Callout,
  Drawer,
  EmptyState,
  LoadState,
  Money,
  PageHeader,
  Sel,
} from "../../components/ui";
import * as SC from "../../lib/sessionCache";
import { SERVER_DATA_UPDATED } from "../../lib/syncEvents";
import { useRequestGuard } from "../../lib/useRequestGuard";
import { currentSession } from "../../lib/webSession";
import type * as AiTypes from "../../types/ai";
import type { Snapshot } from "../../types/user";
import "./dailyReview.css";
type StreamFilter =
  "all" | "unread" | "ai" | "portfolio" | "official" | "signals";
const FILTERS: {
  id: StreamFilter;
  label: string;
  match: (i: AiTypes.DailyReviewFeedItem) => boolean;
}[] = [
  { id: "all", label: "全部动态", match: () => true },
  { id: "unread", label: "仅未读", match: (i) => !i.readAt },
  {
    id: "ai",
    label: "AI 复盘",
    match: (i) => i.kind === "aiInsight" || i.kind === "externalClue",
  },
  {
    id: "portfolio",
    label: "持仓变动",
    match: (i) => i.kind === "portfolioSummary" || i.kind === "holdingMove",
  },
  {
    id: "official",
    label: "官方公告",
    match: (i) => i.kind === "officialAnnouncement",
  },
  {
    id: "signals",
    label: "分红与买点",
    match: (i) => i.kind === "dividendUpdate" || i.kind === "watchSignal",
  },
];
const KIND_META: Record<
  AiTypes.DailyReviewItemKind,
  [string, string, typeof Icons.Sparkles]
> = {
  portfolioSummary: ["持仓日结", "账本事实", Icons.TrendingUp],
  holdingMove: ["持仓异动", "账本事实", Icons.TrendingUp],
  officialAnnouncement: ["巨潮官方公告", "法定披露", Icons.FileText],
  dividendUpdate: ["分红动态", "分红计划", Icons.Bell],
  watchSignal: ["买点观察", "规则信号", Icons.Bell],
  aiInsight: ["AI 每日复盘", "AI 解读", Icons.Sparkles],
  externalClue: ["公开线索", "联网检索", Icons.Globe],
};
const CACHE_KEY = "dailyReview:feed";
const STALE_MS = 60_000;
const INITIAL_VISIBLE = 20;
const LOAD_MORE_STEP = 20;
const clockFormatter = new Intl.DateTimeFormat("zh-CN", {
  month: "2-digit",
  day: "2-digit",
  hour: "2-digit",
  minute: "2-digit",
  hour12: false,
});
const fmtClock = (iso: string) => {
  const d = new Date(iso);
  return Number.isNaN(d.getTime()) ? iso : clockFormatter.format(d);
};
const RANK = { high: 0, medium: 1, normal: 2 } as const;
export function DailyReviewPage({
  snapshot,
  onAsk,
  onOpenSettings,
  flash,
  active = true,
}: {
  snapshot: Snapshot;
  onAsk: (question: string) => void;
  onOpenSettings: () => void;
  flash: (message: string, tone?: "success" | "danger") => void;
  active?: boolean;
}) {
  const [session] = useState(currentSession);
  const initialCache = useRef(
    SC.readSessionCacheEntry<AiTypes.DailyReviewFeedResponse>(
      session,
      CACHE_KEY,
      { ttlMs: STALE_MS },
    ),
  );
  const [feed, setFeed] = useState<AiTypes.DailyReviewFeedResponse | null>(
      () => initialCache.current?.value ?? null,
    ),
    [loading, setLoading] = useState(() => !initialCache.current),
    [loaded, setLoaded] = useState(() => Boolean(initialCache.current)),
    [error, setError] = useState(""),
    [running, setRunning] = useState(false),
    [filter, setFilter] = useState<StreamFilter>("all"),
    [selectedDay, setSelectedDay] = useState(""),
    [selectedSymbol, setSelectedSymbol] = useState(""),
    [visibleCount, setVisibleCount] = useState(INITIAL_VISIBLE),
    [expandedIds, setExpandedIds] = useState<Record<string, boolean>>({}),
    [settingsOpen, setSettingsOpen] = useState(false),
    [draft, setDraft] = useState<AiTypes.DailyReviewSettings>(
      () =>
        initialCache.current?.value.settings ?? {
          enabled: true,
          scheduleTime: "07:30",
          scope: "holdingsAndWatch",
          webSearch: true,
        },
    ),
    [savingSettings, setSavingSettings] = useState(false),
    [invalidationTick, setInvalidationTick] = useState(0);
  const loadedAtRef = useRef(initialCache.current?.updatedAt ?? 0),
    staleRef = useRef(initialCache.current?.stale ?? false),
    loadedRef = useRef(Boolean(initialCache.current));
  loadedRef.current = loaded;
  const guard = useRequestGuard();
  const updateFeed = useCallback(
    (
      updater:
        | AiTypes.DailyReviewFeedResponse
        | ((
            c: AiTypes.DailyReviewFeedResponse | null,
          ) => AiTypes.DailyReviewFeedResponse | null),
    ) => {
      setFeed((c) => {
        const next = typeof updater === "function" ? updater(c) : updater;
        if (next) {
          loadedAtRef.current = Date.now();
          staleRef.current = false;
          SC.writeSessionCache(session, CACHE_KEY, next, { persist: "memory" });
        }
        return next;
      });
    },
    [session],
  );
  const refresh = useCallback(
    async (silent = false) => {
      const ok = guard.begin();
      if (!silent && !loadedRef.current) setLoading(true);
      try {
        const next = await SC.fetchSessionCache(
          session,
          CACHE_KEY,
          () => DailyReviewApi.getDailyReviewFeed({ limit: 80 }),
          { persist: "memory" },
        );
        if (!ok()) return;
        loadedAtRef.current = Date.now();
        staleRef.current = false;
        setFeed(next);
        setDraft(next.settings);
        setLoaded(true);
        setError("");
      } catch (e) {
        if (ok()) setError(String(e));
      } finally {
        if (ok()) setLoading(false);
      }
    },
    [guard, session],
  );
  useEffect(() => {
    const onRemote = () => {
      SC.invalidateSessionCache(session, CACHE_KEY);
      staleRef.current = true;
      setInvalidationTick((v) => v + 1);
    };
    window.addEventListener(SERVER_DATA_UPDATED, onRemote);
    return () => window.removeEventListener(SERVER_DATA_UPDATED, onRemote);
  }, [session]);
  useEffect(() => {
    if (!active) return;
    const cached = SC.readSessionCacheEntry<AiTypes.DailyReviewFeedResponse>(
      session,
      CACHE_KEY,
      { ttlMs: STALE_MS },
    );
    const freshInState =
      loadedRef.current &&
      !staleRef.current &&
      Date.now() - loadedAtRef.current < STALE_MS;
    if (cached && !cached.stale && !staleRef.current) {
      if (!loadedRef.current) {
        setFeed(cached.value);
        setDraft(cached.value.settings);
        setLoaded(true);
        setLoading(false);
      }
      loadedAtRef.current = cached.updatedAt;
      return;
    }
    if (!freshInState) void refresh(loadedRef.current || Boolean(cached));
  }, [active, invalidationTick, refresh, session]);
  useEffect(() => {
    setVisibleCount(INITIAL_VISIBLE);
  }, [filter, selectedDay, selectedSymbol]);
  const handleRunNow = async () => {
    if (running) return;
    setRunning(true);
    setError("");
    try {
      const res = await DailyReviewApi.runDailyReviewNow(
        selectedDay || undefined,
      );
      updateFeed(res.feed);
      setDraft(res.feed.settings);
      flash(
        res.run.status === "degraded"
          ? `已完成 ${res.run.reviewDay} 复盘（含 ${res.run.itemCount} 条动态，AI 已降级）`
          : `已完成 ${res.run.reviewDay} 每日复盘，生成 ${res.run.itemCount} 条信息流动态`,
      );
    } catch (e) {
      setError(String(e));
      flash(String(e), "danger");
    } finally {
      setRunning(false);
    }
  };
  const handleMarkRead = async (id?: string, all = false) => {
    try {
      const res = await DailyReviewApi.markDailyReviewRead(
        all ? { all: true } : { id },
      );
      const now = new Date().toISOString();
      updateFeed((c) =>
        c
          ? {
              ...c,
              unreadCount: res.unreadCount,
              items: c.items.map((i) =>
                all || i.id === id ? { ...i, readAt: i.readAt ?? now } : i,
              ),
            }
          : c,
      );
      if (all) flash("已将全部复盘动态标为已读");
    } catch (e) {
      flash(String(e), "danger");
    }
  };
  const handleSaveSettings = async () => {
    if (savingSettings) return;
    setSavingSettings(true);
    try {
      const saved = await DailyReviewApi.saveDailyReviewSettings(draft);
      updateFeed((c) => (c ? { ...c, settings: saved } : c));
      setDraft(saved);
      setSettingsOpen(false);
      flash("每日自动复盘设置已保存");
    } catch (e) {
      flash(String(e), "danger");
    } finally {
      setSavingSettings(false);
    }
  };
  const trackedSymbols = useMemo(() => {
    const holdingNames = new Map<string, string>();
    for (const h of snapshot.holdings)
      if (h.symbol) holdingNames.set(h.symbol, h.name);
    const map = new Map<string, string>();
    for (const i of feed?.items ?? [])
      if (i.symbol && !map.has(i.symbol))
        map.set(
          i.symbol,
          i.assetName || holdingNames.get(i.symbol) || i.symbol,
        );
    return Array.from(map, ([symbol, name]) => ({ symbol, name }));
  }, [snapshot.holdings, feed?.items]);
  const availableDays = useMemo(
    () =>
      Array.from(
        new Set([
          ...(feed?.runs ?? []).map((r) => r.reviewDay),
          ...(feed?.items ?? []).map((i) => i.reviewDay),
        ]),
      ).sort((a, b) => b.localeCompare(a)),
    [feed?.runs, feed?.items],
  );
  const hasActiveFilters =
    filter !== "all" || Boolean(selectedDay) || Boolean(selectedSymbol);
  const resetFilters = () => (
    setFilter("all"),
    setSelectedDay(""),
    setSelectedSymbol("")
  );
  const visibleItems = useMemo(() => {
    const matcher = FILTERS.find((f) => f.id === filter)!.match;
    return [...(feed?.items ?? [])]
      .filter(
        (i) =>
          matcher(i) &&
          (!selectedDay || i.reviewDay === selectedDay) &&
          (!selectedSymbol || i.symbol === selectedSymbol),
      )
      .sort(
        (a, b) =>
          b.reviewDay.localeCompare(a.reviewDay) ||
          RANK[a.importance] - RANK[b.importance] ||
          b.createdAt.localeCompare(a.createdAt),
      );
  }, [feed?.items, filter, selectedDay, selectedSymbol]);
  const renderedItems = useMemo(
    () => visibleItems.slice(0, visibleCount),
    [visibleItems, visibleCount],
  );
  const remainingCount = visibleItems.length - renderedItems.length;
  const latestRun = feed?.runs[0];
  if (!loaded && (loading || error))
    return (
      <div className="page narrow daily-review-page">
        <PageHeader title="每日复盘" />
        <LoadState
          loading={loading}
          error={error}
          onRetry={() => void refresh()}
        />
      </div>
    );
  const totalItems = feed?.items.length ?? 0;
  return (
    <div className="page narrow daily-review-page">
      <PageHeader
        title="每日复盘"
        action={
          <div className="daily-review-actions">
            {(feed?.unreadCount ?? 0) > 0 && (
              <Act
                c="secondary"
                on={() => void handleMarkRead(undefined, true)}
              >
                <Icons.CheckCheck size={14} />
                全部已读 ({feed?.unreadCount})
              </Act>
            )}
            <Act c="secondary" on={() => setSettingsOpen(true)}>
              <Icons.Settings2 size={14} />
              复盘设置
            </Act>
            <Act c="primary" d={running} on={() => void handleRunNow()}>
              {running ? (
                <Icons.RefreshCw size={14} className="spin" />
              ) : (
                <Icons.Play size={14} />
              )}
              {running ? "正在生成复盘…" : "立即复盘"}
            </Act>
          </div>
        }
      />
      <section className="daily-review-status-bar" aria-label="每日复盘状态">
        <span
          className={`daily-review-status-pill ${feed?.settings.enabled ? "" : "paused"}`}
        >
          <Icons.Clock size={13} />
          {feed?.settings.enabled
            ? `每日 ${feed.settings.scheduleTime} 自动复盘前一日`
            : "自动复盘已暂停"}
        </span>
        <span>
          范围：
          {feed?.settings.scope === "holdingsOnly"
            ? "仅当前持仓"
            : "当前持仓 + 个人自选"}
        </span>
        {latestRun && (
          <span>
            最近复盘：{latestRun.reviewDay}（{latestRun.itemCount} 条动态
            {latestRun.announcementCount > 0
              ? ` · ${latestRun.announcementCount} 条官方公告`
              : ""}
            ）
          </span>
        )}
      </section>
      {error && (
        <Callout
          tone="danger"
          action={<Act on={() => void refresh()}>重试</Act>}
        >
          {error}
        </Callout>
      )}
      {latestRun?.status === "degraded" && latestRun.degradedReason && (
        <Callout
          tone="warning"
          action={
            latestRun.aiStatus === "skippedNoModel" ? (
              <Act c="text-button" on={onOpenSettings}>
                去设置模型
              </Act>
            ) : undefined
          }
        >
          <strong>最近一次复盘处于降级模式：</strong>
          {latestRun.degradedReason}
        </Callout>
      )}
      {totalItems > 0 && (
        <section className="daily-review-filters" aria-label="信息流筛选">
          <div
            className="daily-review-filter-chips"
            role="group"
            aria-label="动态类型筛选"
          >
            {FILTERS.map((t) => (
              <Act
                key={t.id}
                c="feed-chip"
                aria-pressed={filter === t.id}
                on={() => setFilter(t.id)}
              >
                {t.label}
                {t.id === "unread" && (feed?.unreadCount ?? 0) > 0 && (
                  <span className="feed-chip-count">{feed?.unreadCount}</span>
                )}
              </Act>
            ))}
          </div>
          {(trackedSymbols.length > 0 ||
            Boolean(selectedSymbol) ||
            availableDays.length > 1 ||
            Boolean(selectedDay) ||
            hasActiveFilters) && (
            <div className="daily-review-filter-controls">
              {(trackedSymbols.length > 0 || Boolean(selectedSymbol)) && (
                <label className="daily-review-select">
                  <span>标的</span>
                  <Sel
                    label="按标的筛选"
                    v={selectedSymbol}
                    on={setSelectedSymbol}
                    opts={[
                      ["", "全部标的"],
                      ...trackedSymbols.map((s) => [s.symbol, s.name] as const),
                    ]}
                  />
                </label>
              )}
              {(availableDays.length > 1 || Boolean(selectedDay)) && (
                <label className="daily-review-select">
                  <span>日期</span>
                  <Sel
                    label="按复盘日期筛选"
                    v={selectedDay}
                    on={setSelectedDay}
                    opts={[
                      ["", "全部日期"],
                      ...availableDays.map((d) => [d, d] as const),
                    ]}
                  />
                </label>
              )}
              {hasActiveFilters && (
                <Act c="text-button daily-review-reset" on={resetFilters}>
                  重置筛选
                </Act>
              )}
            </div>
          )}
        </section>
      )}
      <section className="daily-review-stream" aria-label="每日复盘信息流">
        {visibleItems.length === 0 ? (
          <EmptyState
            title={
              !hasActiveFilters
                ? "还没有每日复盘动态"
                : "当前筛选条件下没有动态"
            }
            action={
              hasActiveFilters ? (
                <Act c="secondary" on={resetFilters}>
                  重置筛选
                </Act>
              ) : (
                <Act c="primary" d={running} on={() => void handleRunNow()}>
                  <Icons.Play size={14} />
                  立即生成今日复盘流
                </Act>
              )
            }
          >
            {!hasActiveFilters
              ? "点击「立即复盘」马上梳理昨日持仓变动、巨潮官方公告与 AI 复盘要点，之后每日将按设定时间自动更新。"
              : "可重置或切换筛选条件查看其他动态。"}
          </EmptyState>
        ) : (
          <>
            {renderedItems.map((item, idx) => {
              const [author, badge, Icon] = KIND_META[item.kind],
                isUnread = !item.readAt,
                expanded = Boolean(expandedIds[item.id]),
                hasLong =
                  item.body.trim().length > 0 &&
                  item.body.trim() !== item.summary.trim();
              return (
                <div key={item.id}>
                  {(idx === 0 ||
                    renderedItems[idx - 1].reviewDay !== item.reviewDay) && (
                    <div className="feed-day-divider">
                      {item.reviewDay} 复盘
                    </div>
                  )}
                  <article className={`feed-card ${isUnread ? "unread" : ""}`}>
                    <div className="feed-card-head">
                      <div className="feed-author">
                        <span className={`feed-avatar kind-${item.kind}`}>
                          <Icon size={13} />
                        </span>
                        <span className="feed-author-name">{author}</span>
                        <Badge
                          tone={
                            item.importance === "high"
                              ? "warning"
                              : item.origin === "officialFiling"
                                ? "info"
                                : "neutral"
                          }
                        >
                          {badge}
                        </Badge>
                        {item.importance === "high" && (
                          <Badge tone="warning">重要</Badge>
                        )}
                        {isUnread && (
                          <span
                            className="feed-unread-dot"
                            aria-label="未读动态"
                          />
                        )}
                        <span className="feed-time">
                          {fmtClock(item.createdAt)}
                        </span>
                      </div>
                      {item.assetName && (
                        <div className="feed-head-badges">
                          <Badge>
                            {item.assetName}
                            {item.symbol ? ` (${item.symbol})` : ""}
                          </Badge>
                        </div>
                      )}
                    </div>
                    <h3 className="feed-card-title">{item.title}</h3>
                    <p className="feed-card-summary">{item.summary}</p>
                    {item.metrics.length > 0 && (
                      <div className="feed-metrics">
                        {item.metrics.map((m, i) => (
                          <div
                            key={`${m.label}-${i}`}
                            className={`feed-metric tone-${m.tone}`}
                          >
                            <span className="feed-metric-label">{m.label}</span>
                            {m.sensitive ? (
                              <Money className="feed-metric-value">
                                {m.value}
                              </Money>
                            ) : (
                              <span className="feed-metric-value">
                                {m.value}
                              </span>
                            )}
                          </div>
                        ))}
                      </div>
                    )}
                    {hasLong && expanded && (
                      <p className="feed-card-body">{item.body}</p>
                    )}
                    {item.sources.length > 0 && (
                      <div className="feed-sources">
                        {item.sources.map((src, i) => {
                          const text = `${src.publisher ? `[${src.publisher}] ` : ""}${src.label}${src.publishedOn ? ` (${src.publishedOn})` : ""}`;
                          return src.url ? (
                            <a
                              key={`${src.url}-${i}`}
                              className="feed-source-link"
                              href={src.url}
                              target="_blank"
                              rel="noopener noreferrer"
                            >
                              <Icons.ExternalLink size={13} />
                              <span>{text}</span>
                            </a>
                          ) : (
                            <span
                              key={`${src.label}-${i}`}
                              className="feed-time"
                            >
                              {text}
                            </span>
                          );
                        })}
                      </div>
                    )}
                    <div className="feed-card-footer">
                      <div className="feed-tags">
                        {item.tags.map((t) => (
                          <span key={t} className="feed-tag">
                            #{t}
                          </span>
                        ))}
                      </div>
                      <div className="feed-footer-actions">
                        {hasLong && (
                          <Act
                            c="feed-action-btn"
                            on={() =>
                              setExpandedIds((p) => ({
                                ...p,
                                [item.id]: !p[item.id],
                              }))
                            }
                          >
                            {expanded ? "收起详情" : "展开全文"}
                          </Act>
                        )}
                        {isUnread && (
                          <Act
                            c="feed-action-btn"
                            on={() => void handleMarkRead(item.id, false)}
                          >
                            <Icons.Check size={14} />
                            已读
                          </Act>
                        )}
                        <Act
                          c="feed-action-btn primary-link"
                          on={() =>
                            onAsk(
                              item.askPrompt ||
                                `请结合我的持仓深入分析「${item.title}」：${item.summary}`,
                            )
                          }
                        >
                          <Icons.MessageSquare size={14} />问 AI 深聊
                        </Act>
                      </div>
                    </div>
                  </article>
                </div>
              );
            })}
            {remainingCount > 0 && (
              <div className="daily-review-load-more">
                <Act
                  c="secondary"
                  on={() => setVisibleCount((n) => n + LOAD_MORE_STEP)}
                >
                  加载更多（剩余 {remainingCount} 条）
                </Act>
              </div>
            )}
          </>
        )}
      </section>
      {settingsOpen && (
        <Drawer
          title="每日自动复盘设置"
          busy={savingSettings}
          onClose={() => setSettingsOpen(false)}
        >
          <div className="daily-review-settings-form">
            <label className="daily-review-toggle">
              <div>
                <span>开启每日自动复盘</span>
                <small>
                  每日到达设定时间后自动拉取前一日持仓变动与巨潮官方公告，并调用
                  AI 生成复盘动态
                </small>
              </div>
              <input
                type="checkbox"
                checked={draft.enabled}
                onChange={(e) =>
                  setDraft((p) => ({ ...p, enabled: e.target.checked }))
                }
              />
            </label>
            <label className="daily-review-setting-row">
              <span>
                每日自动触发时间（账号时区 {feed?.timezone || "Asia/Shanghai"}）
              </span>
              <input
                type="time"
                value={draft.scheduleTime}
                onChange={(e) =>
                  setDraft((p) => ({ ...p, scheduleTime: e.target.value }))
                }
              />
            </label>
            <label className="daily-review-setting-row">
              <span>复盘跟踪范围</span>
              <Sel
                v={draft.scope}
                on={(v) =>
                  setDraft((p) => ({
                    ...p,
                    scope: v as AiTypes.DailyReviewSettings["scope"],
                  }))
                }
                opts={[
                  ["holdingsAndWatch", "当前持仓 + 个人自选"],
                  ["holdingsOnly", "仅当前持仓"],
                ]}
              />
            </label>
            <label className="daily-review-toggle">
              <div>
                <span>允许公开联网检索</span>
                <small>
                  仅发送公开股票代码与公司名称检索近期行业/公司公开线索，不发送个人金额与账本
                </small>
              </div>
              <input
                type="checkbox"
                checked={draft.webSearch}
                onChange={(e) =>
                  setDraft((p) => ({ ...p, webSearch: e.target.checked }))
                }
              />
            </label>
            <div className="form-actions">
              <Act
                c="primary"
                d={savingSettings}
                on={() => void handleSaveSettings()}
              >
                {savingSettings ? "保存中…" : "保存设置"}
              </Act>
            </div>
            {(feed?.runs.length ?? 0) > 0 && (
              <div>
                <strong>近期自动/手动运行记录</strong>
                <div className="daily-review-run-history">
                  {feed?.runs.slice(0, 8).map((r) => (
                    <div key={r.id} className="daily-review-run-item">
                      <span>
                        {r.reviewDay} ·{" "}
                        {r.trigger === "scheduled" ? "定时" : "手动"} ·{" "}
                        {r.itemCount} 条
                      </span>
                      <Badge
                        tone={
                          r.status === "completed"
                            ? "success"
                            : r.status === "degraded"
                              ? "warning"
                              : "neutral"
                        }
                      >
                        {r.status === "completed"
                          ? "完整完成"
                          : r.status === "degraded"
                            ? "已降级"
                            : "失败"}
                      </Badge>
                    </div>
                  ))}
                </div>
              </div>
            )}
          </div>
        </Drawer>
      )}
    </div>
  );
}
