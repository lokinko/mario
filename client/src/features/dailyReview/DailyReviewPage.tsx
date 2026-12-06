import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  Bell,
  Check,
  CheckCheck,
  Clock,
  ExternalLink,
  FileText,
  Globe,
  MessageSquare,
  Play,
  RefreshCw,
  Settings2,
  Sparkles,
  TrendingUp,
} from "lucide-react";
import {
  getDailyReviewFeed,
  markDailyReviewRead,
  runDailyReviewNow,
  saveDailyReviewSettings,
} from "../../api/dailyReview";
import { Money } from "../../components/AmountPrivacy";
import { Badge } from "../../components/Badge";
import { Callout } from "../../components/Callout";
import { Drawer } from "../../components/Drawer";
import { EmptyState } from "../../components/EmptyState";
import { LoadState } from "../../components/LoadState";
import { PageHeader } from "../../components/PageHeader";
import { useRequestGuard } from "../../lib/useRequestGuard";
import { currentSession } from "../../lib/webSession";
import {
  fetchSessionCache,
  invalidateSessionCache,
  readSessionCacheEntry,
  writeSessionCache,
} from "../../lib/sessionCache";
import { SERVER_DATA_UPDATED } from "../../lib/syncEvents";
import type {
  DailyReviewFeedItem,
  DailyReviewFeedResponse,
  DailyReviewItemKind,
  DailyReviewSettings,
} from "../../types/ai";
import type { Snapshot } from "../../types/user";
import "./dailyReview.css";

type StreamFilter =
  "all" | "unread" | "ai" | "portfolio" | "official" | "signals";

const filterTabs: { id: StreamFilter; label: string }[] = [
  { id: "all", label: "全部动态" },
  { id: "unread", label: "仅未读" },
  { id: "ai", label: "AI 复盘" },
  { id: "portfolio", label: "持仓变动" },
  { id: "official", label: "官方公告" },
  { id: "signals", label: "分红与买点" },
];

const kindMeta: Record<DailyReviewItemKind, { author: string; badge: string }> =
  {
    portfolioSummary: { author: "持仓日结", badge: "账本事实" },
    holdingMove: { author: "持仓异动", badge: "账本事实" },
    officialAnnouncement: { author: "巨潮官方公告", badge: "法定披露" },
    dividendUpdate: { author: "分红动态", badge: "分红计划" },
    watchSignal: { author: "买点观察", badge: "规则信号" },
    aiInsight: { author: "AI 每日复盘", badge: "AI 解读" },
    externalClue: { author: "公开线索", badge: "联网检索" },
  };

function kindIcon(kind: DailyReviewItemKind) {
  switch (kind) {
    case "portfolioSummary":
    case "holdingMove":
      return <TrendingUp size={13} />;
    case "officialAnnouncement":
      return <FileText size={13} />;
    case "dividendUpdate":
    case "watchSignal":
      return <Bell size={13} />;
    case "externalClue":
      return <Globe size={13} />;
    case "aiInsight":
      return <Sparkles size={13} />;
  }
}

const DAILY_REVIEW_CACHE_KEY = "dailyReview:feed";
const DAILY_REVIEW_STALE_MS = 60_000;
const INITIAL_VISIBLE_COUNT = 20;
const LOAD_MORE_STEP = 20;

const clockFormatter = new Intl.DateTimeFormat("zh-CN", {
  month: "2-digit",
  day: "2-digit",
  hour: "2-digit",
  minute: "2-digit",
  hour12: false,
});

function formatClock(iso: string): string {
  const parsed = new Date(iso);
  if (Number.isNaN(parsed.getTime())) return iso;
  return clockFormatter.format(parsed);
}

function matchesFilter(
  item: DailyReviewFeedItem,
  filter: StreamFilter,
): boolean {
  switch (filter) {
    case "all":
      return true;
    case "unread":
      return !item.readAt;
    case "ai":
      return item.kind === "aiInsight" || item.kind === "externalClue";
    case "portfolio":
      return item.kind === "portfolioSummary" || item.kind === "holdingMove";
    case "official":
      return item.kind === "officialAnnouncement";
    case "signals":
      return item.kind === "dividendUpdate" || item.kind === "watchSignal";
  }
}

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
    readSessionCacheEntry<DailyReviewFeedResponse>(
      session,
      DAILY_REVIEW_CACHE_KEY,
      { ttlMs: DAILY_REVIEW_STALE_MS },
    ),
  );
  const [feed, setFeed] = useState<DailyReviewFeedResponse | null>(
    () => initialCache.current?.value ?? null,
  );
  const [loading, setLoading] = useState(() => !initialCache.current);
  const [loaded, setLoaded] = useState(() => Boolean(initialCache.current));
  const [error, setError] = useState("");
  const [running, setRunning] = useState(false);
  const [filter, setFilter] = useState<StreamFilter>("all");
  const [selectedDay, setSelectedDay] = useState("");
  const [selectedSymbol, setSelectedSymbol] = useState("");
  const [visibleCount, setVisibleCount] = useState(INITIAL_VISIBLE_COUNT);
  const [expandedIds, setExpandedIds] = useState<Record<string, boolean>>({});
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [settingsDraft, setSettingsDraft] = useState<DailyReviewSettings>(
    () =>
      initialCache.current?.value.settings ?? {
        enabled: true,
        scheduleTime: "07:30",
        scope: "holdingsAndWatch",
        webSearch: true,
      },
  );
  const [savingSettings, setSavingSettings] = useState(false);
  const [invalidationTick, setInvalidationTick] = useState(0);
  const loadedAtRef = useRef<number>(initialCache.current?.updatedAt ?? 0);
  const staleRef = useRef<boolean>(initialCache.current?.stale ?? false);
  const loadedRef = useRef<boolean>(Boolean(initialCache.current));
  loadedRef.current = loaded;
  const requestGuard = useRequestGuard();

  const updateFeed = useCallback(
    (
      updater:
        | DailyReviewFeedResponse
        | ((
            current: DailyReviewFeedResponse | null,
          ) => DailyReviewFeedResponse | null),
    ) => {
      setFeed((current) => {
        const next = typeof updater === "function" ? updater(current) : updater;
        if (next) {
          loadedAtRef.current = Date.now();
          staleRef.current = false;
          writeSessionCache(session, DAILY_REVIEW_CACHE_KEY, next, {
            persist: "memory",
          });
        }
        return next;
      });
    },
    [session],
  );

  const refresh = useCallback(
    async (silent = false) => {
      const isCurrent = requestGuard.begin();
      if (!silent && !loadedRef.current) setLoading(true);
      try {
        const nextFeed = await fetchSessionCache(
          session,
          DAILY_REVIEW_CACHE_KEY,
          () => getDailyReviewFeed({ limit: 80 }),
          { persist: "memory" },
        );
        if (!isCurrent()) return;
        loadedAtRef.current = Date.now();
        staleRef.current = false;
        setFeed(nextFeed);
        setSettingsDraft(nextFeed.settings);
        setLoaded(true);
        setError("");
      } catch (nextError) {
        if (isCurrent()) setError(String(nextError));
      } finally {
        if (isCurrent()) setLoading(false);
      }
    },
    [requestGuard, session],
  );

  useEffect(() => {
    const onRemoteUpdate = () => {
      invalidateSessionCache(session, DAILY_REVIEW_CACHE_KEY);
      staleRef.current = true;
      setInvalidationTick((value) => value + 1);
    };
    window.addEventListener(SERVER_DATA_UPDATED, onRemoteUpdate);
    return () =>
      window.removeEventListener(SERVER_DATA_UPDATED, onRemoteUpdate);
  }, [session]);

  useEffect(() => {
    if (!active) return;
    const cached = readSessionCacheEntry<DailyReviewFeedResponse>(
      session,
      DAILY_REVIEW_CACHE_KEY,
      { ttlMs: DAILY_REVIEW_STALE_MS },
    );
    const hasFreshInState =
      loadedRef.current &&
      !staleRef.current &&
      Date.now() - loadedAtRef.current < DAILY_REVIEW_STALE_MS;
    if (cached && !cached.stale && !staleRef.current) {
      if (!loadedRef.current) {
        setFeed(cached.value);
        setSettingsDraft(cached.value.settings);
        setLoaded(true);
        setLoading(false);
      }
      loadedAtRef.current = cached.updatedAt;
      return;
    }
    if (!hasFreshInState) {
      void refresh(loadedRef.current || Boolean(cached));
    }
  }, [active, invalidationTick, refresh, session]);

  useEffect(() => {
    setVisibleCount(INITIAL_VISIBLE_COUNT);
  }, [filter, selectedDay, selectedSymbol]);

  const handleRunNow = async () => {
    if (running) return;
    setRunning(true);
    setError("");
    try {
      const result = await runDailyReviewNow(selectedDay || undefined);
      updateFeed(result.feed);
      setSettingsDraft(result.feed.settings);
      if (result.run.status === "degraded") {
        flash(
          `已完成 ${result.run.reviewDay} 复盘（含 ${result.run.itemCount} 条动态，AI 已降级）`,
        );
      } else {
        flash(
          `已完成 ${result.run.reviewDay} 每日复盘，生成 ${result.run.itemCount} 条信息流动态`,
        );
      }
    } catch (nextError) {
      const msg = String(nextError);
      setError(msg);
      flash(msg, "danger");
    } finally {
      setRunning(false);
    }
  };

  const handleMarkRead = async (id?: string, all = false) => {
    try {
      const result = await markDailyReviewRead(all ? { all: true } : { id });
      const now = new Date().toISOString();
      updateFeed((current) =>
        current
          ? {
              ...current,
              unreadCount: result.unreadCount,
              items: current.items.map((item) =>
                all || item.id === id
                  ? { ...item, readAt: item.readAt ?? now }
                  : item,
              ),
            }
          : current,
      );
      if (all) flash("已将全部复盘动态标为已读");
    } catch (nextError) {
      flash(String(nextError), "danger");
    }
  };

  const handleSaveSettings = async () => {
    if (savingSettings) return;
    setSavingSettings(true);
    try {
      const saved = await saveDailyReviewSettings(settingsDraft);
      updateFeed((current) =>
        current ? { ...current, settings: saved } : current,
      );
      setSettingsDraft(saved);
      setSettingsOpen(false);
      flash("每日自动复盘设置已保存");
    } catch (nextError) {
      flash(String(nextError), "danger");
    } finally {
      setSavingSettings(false);
    }
  };

  const trackedSymbols = useMemo(() => {
    const holdingNames = new Map<string, string>();
    for (const holding of snapshot.holdings) {
      if (holding.symbol) holdingNames.set(holding.symbol, holding.name);
    }
    const map = new Map<string, string>();
    for (const item of feed?.items ?? []) {
      if (item.symbol && !map.has(item.symbol)) {
        map.set(
          item.symbol,
          item.assetName || holdingNames.get(item.symbol) || item.symbol,
        );
      }
    }
    return Array.from(map.entries()).map(([symbol, name]) => ({
      symbol,
      name,
    }));
  }, [snapshot.holdings, feed?.items]);

  const availableDays = useMemo(() => {
    const set = new Set<string>();
    for (const run of feed?.runs ?? []) set.add(run.reviewDay);
    for (const item of feed?.items ?? []) set.add(item.reviewDay);
    return Array.from(set).sort((a, b) => b.localeCompare(a));
  }, [feed?.runs, feed?.items]);

  const hasActiveFilters =
    filter !== "all" || Boolean(selectedDay) || Boolean(selectedSymbol);

  const resetFilters = () => {
    setFilter("all");
    setSelectedDay("");
    setSelectedSymbol("");
  };

  const visibleItems = useMemo(() => {
    const importanceOrder = { high: 0, medium: 1, normal: 2 } as const;
    return [...(feed?.items ?? [])]
      .filter((item) => {
        if (!matchesFilter(item, filter)) return false;
        if (selectedDay && item.reviewDay !== selectedDay) return false;
        if (selectedSymbol && item.symbol !== selectedSymbol) return false;
        return true;
      })
      .sort((a, b) => {
        if (a.reviewDay !== b.reviewDay)
          return b.reviewDay.localeCompare(a.reviewDay);
        const rankDiff =
          importanceOrder[a.importance] - importanceOrder[b.importance];
        if (rankDiff !== 0) return rankDiff;
        return b.createdAt.localeCompare(a.createdAt);
      });
  }, [feed?.items, filter, selectedDay, selectedSymbol]);

  const renderedItems = useMemo(
    () => visibleItems.slice(0, visibleCount),
    [visibleItems, visibleCount],
  );
  const remainingCount = visibleItems.length - renderedItems.length;

  const latestRun = feed?.runs[0];

  if (!loaded && (loading || error)) {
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
  }

  const totalItems = feed?.items.length ?? 0;

  return (
    <div className="page narrow daily-review-page">
      <PageHeader
        title="每日复盘"
        action={
          <div className="daily-review-actions">
            {(feed?.unreadCount ?? 0) > 0 && (
              <button
                type="button"
                className="secondary"
                onClick={() => void handleMarkRead(undefined, true)}
              >
                <CheckCheck size={14} />
                全部已读 ({feed?.unreadCount})
              </button>
            )}
            <button
              type="button"
              className="secondary"
              onClick={() => setSettingsOpen(true)}
            >
              <Settings2 size={14} />
              复盘设置
            </button>
            <button
              type="button"
              className="primary"
              disabled={running}
              onClick={() => void handleRunNow()}
            >
              {running ? (
                <RefreshCw size={14} className="spin" />
              ) : (
                <Play size={14} />
              )}
              {running ? "正在生成复盘…" : "立即复盘"}
            </button>
          </div>
        }
      />

      <section className="daily-review-status-bar" aria-label="每日复盘状态">
        <span
          className={`daily-review-status-pill ${feed?.settings.enabled ? "" : "paused"}`}
        >
          <Clock size={13} />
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
          action={<button onClick={() => void refresh()}>重试</button>}
        >
          {error}
        </Callout>
      )}

      {latestRun?.status === "degraded" && latestRun.degradedReason && (
        <Callout
          tone="warning"
          action={
            latestRun.aiStatus === "skippedNoModel" ? (
              <button
                type="button"
                className="text-button"
                onClick={onOpenSettings}
              >
                去设置模型
              </button>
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
            {filterTabs.map((tab) => (
              <button
                key={tab.id}
                type="button"
                className="feed-chip"
                aria-pressed={filter === tab.id}
                onClick={() => setFilter(tab.id)}
              >
                {tab.label}
                {tab.id === "unread" && (feed?.unreadCount ?? 0) > 0 && (
                  <span className="feed-chip-count">{feed?.unreadCount}</span>
                )}
              </button>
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
                  <select
                    aria-label="按标的筛选"
                    value={selectedSymbol}
                    onChange={(event) => setSelectedSymbol(event.target.value)}
                  >
                    <option value="">全部标的</option>
                    {trackedSymbols.map((stock) => (
                      <option key={stock.symbol} value={stock.symbol}>
                        {stock.name}
                      </option>
                    ))}
                  </select>
                </label>
              )}
              {(availableDays.length > 1 || Boolean(selectedDay)) && (
                <label className="daily-review-select">
                  <span>日期</span>
                  <select
                    aria-label="按复盘日期筛选"
                    value={selectedDay}
                    onChange={(event) => setSelectedDay(event.target.value)}
                  >
                    <option value="">全部日期</option>
                    {availableDays.map((day) => (
                      <option key={day} value={day}>
                        {day}
                      </option>
                    ))}
                  </select>
                </label>
              )}
              {hasActiveFilters && (
                <button
                  type="button"
                  className="text-button daily-review-reset"
                  onClick={resetFilters}
                >
                  重置筛选
                </button>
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
                <button
                  type="button"
                  className="secondary"
                  onClick={resetFilters}
                >
                  重置筛选
                </button>
              ) : (
                <button
                  type="button"
                  className="primary"
                  disabled={running}
                  onClick={() => void handleRunNow()}
                >
                  <Play size={14} />
                  立即生成今日复盘流
                </button>
              )
            }
          >
            {!hasActiveFilters
              ? "点击「立即复盘」马上梳理昨日持仓变动、巨潮官方公告与 AI 复盘要点，之后每日将按设定时间自动更新。"
              : "可重置或切换筛选条件查看其他动态。"}
          </EmptyState>
        ) : (
          <>
            {renderedItems.map((item, index) => {
              const showDayHeader =
                index === 0 ||
                renderedItems[index - 1].reviewDay !== item.reviewDay;
              const meta = kindMeta[item.kind];
              const isUnread = !item.readAt;
              const expanded = Boolean(expandedIds[item.id]);
              const hasLongBody =
                item.body.trim().length > 0 &&
                item.body.trim() !== item.summary.trim();

<<<<<<< HEAD
              return (
                <div key={item.id}>
                  {showDayHeader && (
                    <div className="feed-day-divider">
                      {item.reviewDay} 复盘
                    </div>
                  )}
                  <article className={`feed-card ${isUnread ? "unread" : ""}`}>
                    <div className="feed-card-head">
                      <div className="feed-author">
                        <span className={`feed-avatar kind-${item.kind}`}>
                          {kindIcon(item.kind)}
                        </span>
                        <div className="feed-author-meta">
                          <div className="feed-author-line">
                            <span className="feed-author-name">
                              {meta.author}
                            </span>
                            <Badge
                              tone={
                                item.importance === "high"
                                  ? "warning"
                                  : item.origin === "officialFiling"
                                    ? "info"
                                    : "neutral"
                              }
                            >
                              {meta.badge}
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
                          </div>
                          <span className="feed-time">
                            复盘日 {item.reviewDay} ·{" "}
                            {formatClock(item.createdAt)}
                          </span>
                        </div>
                      </div>
                      <div className="feed-head-badges">
                        {item.assetName && (
                          <Badge>
                            {item.assetName}
                            {item.symbol ? ` (${item.symbol})` : ""}
                          </Badge>
                        )}
                      </div>
                    </div>
=======
            return (
              <div key={item.id}>
                {showDayHeader && (
                  <div className="feed-day-divider">{item.reviewDay} 复盘</div>
                )}
                <article className={`feed-card ${isUnread ? "unread" : ""}`}>
                  <div className="feed-card-head">
                    <div className="feed-author">
                      <span className={`feed-avatar kind-${item.kind}`}>
                        {kindIcon(item.kind)}
                      </span>
                      <span className="feed-author-name">{meta.author}</span>
                      <Badge
                        tone={
                          item.importance === "high"
                            ? "warning"
                            : item.origin === "officialFiling"
                              ? "info"
                              : "neutral"
                        }
                      >
                        {meta.badge}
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
                        {formatClock(item.createdAt)}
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
>>>>>>> main

                    <h3 className="feed-card-title">{item.title}</h3>
                    <p className="feed-card-summary">{item.summary}</p>

                    {item.metrics.length > 0 && (
                      <div className="feed-metrics">
                        {item.metrics.map((metric, idx) => (
                          <div
                            key={`${metric.label}-${idx}`}
                            className={`feed-metric tone-${metric.tone}`}
                          >
                            <span className="feed-metric-label">
                              {metric.label}
                            </span>
                            {metric.sensitive ? (
                              <Money className="feed-metric-value">
                                {metric.value}
                              </Money>
                            ) : (
                              <span className="feed-metric-value">
                                {metric.value}
                              </span>
                            )}
                          </div>
                        ))}
                      </div>
                    )}

                    {hasLongBody && expanded && (
                      <p className="feed-card-body">{item.body}</p>
                    )}

                    {item.sources.length > 0 && (
                      <div className="feed-sources">
                        {item.sources.map((src, idx) =>
                          src.url ? (
                            <a
                              key={`${src.url}-${idx}`}
                              className="feed-source-link"
                              href={src.url}
                              target="_blank"
                              rel="noopener noreferrer"
                            >
                              <ExternalLink size={13} />
                              <span>
                                {src.publisher ? `[${src.publisher}] ` : ""}
                                {src.label}
                                {src.publishedOn ? ` (${src.publishedOn})` : ""}
                              </span>
                            </a>
                          ) : (
                            <span
                              key={`${src.label}-${idx}`}
                              className="feed-time"
                            >
                              {src.publisher ? `[${src.publisher}] ` : ""}
                              {src.label}
                            </span>
                          ),
                        )}
                      </div>
                    )}

                    <div className="feed-card-footer">
                      <div className="feed-tags">
                        {item.tags.map((tag) => (
                          <span key={tag} className="feed-tag">
                            #{tag}
                          </span>
                        ))}
                      </div>
                      <div className="feed-footer-actions">
                        {hasLongBody && (
                          <button
                            type="button"
                            className="feed-action-btn"
                            onClick={() =>
                              setExpandedIds((prev) => ({
                                ...prev,
                                [item.id]: !prev[item.id],
                              }))
                            }
                          >
                            {expanded ? "收起详情" : "展开全文"}
                          </button>
                        )}
                        {isUnread && (
                          <button
                            type="button"
                            className="feed-action-btn"
                            onClick={() => void handleMarkRead(item.id, false)}
                          >
                            <Check size={14} />
                            已读
                          </button>
                        )}
                        <button
                          type="button"
                          className="feed-action-btn primary-link"
                          onClick={() =>
                            onAsk(
                              item.askPrompt ||
                                `请结合我的持仓深入分析「${item.title}」：${item.summary}`,
                            )
                          }
                        >
                          <MessageSquare size={14} />问 AI 深聊
                        </button>
                      </div>
                    </div>
                  </article>
                </div>
              );
            })}
            {remainingCount > 0 && (
              <div className="daily-review-load-more">
                <button
                  type="button"
                  className="secondary"
                  onClick={() =>
                    setVisibleCount((count) => count + LOAD_MORE_STEP)
                  }
                >
                  加载更多（剩余 {remainingCount} 条）
                </button>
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
                checked={settingsDraft.enabled}
                onChange={(event) =>
                  setSettingsDraft((prev) => ({
                    ...prev,
                    enabled: event.target.checked,
                  }))
                }
              />
            </label>

            <label className="daily-review-setting-row">
              <span>
                每日自动触发时间（账号时区 {feed?.timezone || "Asia/Shanghai"}）
              </span>
              <input
                type="time"
                value={settingsDraft.scheduleTime}
                onChange={(event) =>
                  setSettingsDraft((prev) => ({
                    ...prev,
                    scheduleTime: event.target.value,
                  }))
                }
              />
            </label>

            <label className="daily-review-setting-row">
              <span>复盘跟踪范围</span>
              <select
                value={settingsDraft.scope}
                onChange={(event) =>
                  setSettingsDraft((prev) => ({
                    ...prev,
                    scope: event.target.value as DailyReviewSettings["scope"],
                  }))
                }
              >
                <option value="holdingsAndWatch">当前持仓 + 个人自选</option>
                <option value="holdingsOnly">仅当前持仓</option>
              </select>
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
                checked={settingsDraft.webSearch}
                onChange={(event) =>
                  setSettingsDraft((prev) => ({
                    ...prev,
                    webSearch: event.target.checked,
                  }))
                }
              />
            </label>

            <div className="form-actions">
              <button
                type="button"
                className="primary"
                disabled={savingSettings}
                onClick={() => void handleSaveSettings()}
              >
                {savingSettings ? "保存中…" : "保存设置"}
              </button>
            </div>

            {(feed?.runs.length ?? 0) > 0 && (
              <div>
                <strong>近期自动/手动运行记录</strong>
                <div className="daily-review-run-history">
                  {feed?.runs.slice(0, 8).map((run) => (
                    <div key={run.id} className="daily-review-run-item">
                      <span>
                        {run.reviewDay} ·{" "}
                        {run.trigger === "scheduled" ? "定时" : "手动"} ·{" "}
                        {run.itemCount} 条
                      </span>
                      <Badge
                        tone={
                          run.status === "completed"
                            ? "success"
                            : run.status === "degraded"
                              ? "warning"
                              : "neutral"
                        }
                      >
                        {run.status === "completed"
                          ? "完整完成"
                          : run.status === "degraded"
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
