import { useCallback, useEffect, useMemo, useState } from "react";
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
import { useRequestGuard } from "../../lib/useRequestGuard";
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
const fmtClock = (iso: string) => {
  const d = new Date(iso);
  return Number.isNaN(d.getTime())
    ? iso
    : d.toLocaleString("zh-CN", {
        month: "2-digit",
        day: "2-digit",
        hour: "2-digit",
        minute: "2-digit",
      });
};
const RANK = { high: 0, medium: 1, normal: 2 } as const;
export function DailyReviewPage({
  snapshot,
  onAsk,
  onOpenSettings,
  flash,
}: {
  snapshot: Snapshot;
  onAsk: (question: string) => void;
  onOpenSettings: () => void;
  flash: (message: string, tone?: "success" | "danger") => void;
}) {
  const [feed, setFeed] = useState<AiTypes.DailyReviewFeedResponse | null>(
      null,
    ),
    [loading, setLoading] = useState(true),
    [loaded, setLoaded] = useState(false),
    [error, setError] = useState(""),
    [running, setRunning] = useState(false),
    [filter, setFilter] = useState<StreamFilter>("all"),
    [selectedDay, setSelectedDay] = useState(""),
    [selectedSymbol, setSelectedSymbol] = useState(""),
    [expandedIds, setExpandedIds] = useState<Record<string, boolean>>({}),
    [settingsOpen, setSettingsOpen] = useState(false),
    [draft, setDraft] = useState<AiTypes.DailyReviewSettings>({
      enabled: true,
      scheduleTime: "07:30",
      scope: "holdingsAndWatch",
      webSearch: true,
    }),
    [savingSettings, setSavingSettings] = useState(false);
  const guard = useRequestGuard();
  const refresh = useCallback(async () => {
    const ok = guard.begin();
    setLoading(true);
    try {
      const next = await DailyReviewApi.getDailyReviewFeed({ limit: 80 });
      if (!ok()) return;
      setFeed(next);
      setDraft(next.settings);
      setLoaded(true);
      setError("");
    } catch (e) {
      if (ok()) setError(String(e));
    } finally {
      if (ok()) setLoading(false);
    }
  }, [guard]);
  useEffect(() => {
    void refresh();
  }, [refresh]);
  const handleRunNow = async () => {
    if (running) return;
    setRunning(true);
    setError("");
    try {
      const res = await DailyReviewApi.runDailyReviewNow(
        selectedDay || undefined,
      );
      setFeed(res.feed);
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
      setFeed((c) =>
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
      setFeed((c) => (c ? { ...c, settings: saved } : c));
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
    const map = new Map<string, string>();
    for (const h of snapshot.holdings) if (h.symbol) map.set(h.symbol, h.name);
    for (const i of feed?.items ?? [])
      if (i.symbol && !map.has(i.symbol))
        map.set(i.symbol, i.assetName || i.symbol);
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
  return (
    <div className="page narrow daily-review-page">
      <PageHeader title="每日复盘" />
      <section className="daily-review-hero" aria-label="每日复盘状态">
        <div className="daily-review-status-meta">
          <span
            className={`daily-review-status-pill ${feed?.settings.enabled ? "" : "paused"}`}
          >
            <Icons.Clock size={14} />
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
        </div>
        <div className="daily-review-actions">
          <Act c="primary" d={running} on={() => void handleRunNow()}>
            {running ? (
              <Icons.RefreshCw size={15} className="spin" />
            ) : (
              <Icons.Play size={15} />
            )}
            {running ? "正在生成复盘…" : "立即复盘"}
          </Act>
          {(feed?.unreadCount ?? 0) > 0 && (
            <Act c="secondary" on={() => void handleMarkRead(undefined, true)}>
              <Icons.CheckCheck size={15} />
              全部已读 ({feed?.unreadCount})
            </Act>
          )}
          <Act c="secondary" on={() => setSettingsOpen(true)}>
            <Icons.Settings2 size={15} />
            复盘设置
          </Act>
        </div>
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
      <section className="daily-review-filters" aria-label="信息流筛选">
        <div
          className="daily-review-filter-row"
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
          {availableDays.length > 0 && (
            <label className="daily-review-day-select">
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
        </div>
        {trackedSymbols.length > 0 && (
          <div
            className="daily-review-filter-row"
            role="group"
            aria-label="按标的筛选"
          >
            <Act
              c="feed-chip symbol-chip"
              aria-pressed={!selectedSymbol}
              on={() => setSelectedSymbol("")}
            >
              全部标的
            </Act>
            {trackedSymbols.slice(0, 12).map((s) => (
              <Act
                key={s.symbol}
                c="feed-chip symbol-chip"
                aria-pressed={selectedSymbol === s.symbol}
                on={() =>
                  setSelectedSymbol((c) => (c === s.symbol ? "" : s.symbol))
                }
              >
                {s.name}
              </Act>
            ))}
          </div>
        )}
      </section>
      <section className="daily-review-stream" aria-label="每日复盘信息流">
        {visibleItems.length === 0 ? (
          <EmptyState
            title={
              filter === "all" && !selectedDay && !selectedSymbol
                ? "还没有每日复盘动态"
                : "当前筛选条件下没有动态"
            }
            action={
              <Act c="primary" d={running} on={() => void handleRunNow()}>
                <Icons.Play size={15} />
                立即生成今日复盘流
              </Act>
            }
          >
            {filter === "all" && !selectedDay && !selectedSymbol
              ? "点击「立即复盘」马上梳理昨日持仓变动、巨潮官方公告与 AI 复盘要点，之后每日将按设定时间自动更新。"
              : "可切换筛选条件或点击「立即复盘」生成最新内容。"}
          </EmptyState>
        ) : (
          visibleItems.map((item, idx) => {
            const [author, badge, Icon] = KIND_META[item.kind],
              isUnread = !item.readAt,
              expanded = Boolean(expandedIds[item.id]),
              hasLong =
                item.body.trim().length > 0 &&
                item.body.trim() !== item.summary.trim();
            return (
              <div key={item.id}>
                {(idx === 0 ||
                  visibleItems[idx - 1].reviewDay !== item.reviewDay) && (
                  <div className="feed-day-divider">{item.reviewDay} 复盘</div>
                )}
                <article className={`feed-card ${isUnread ? "unread" : ""}`}>
                  <div className="feed-card-head">
                    <div className="feed-author">
                      <span className={`feed-avatar kind-${item.kind}`}>
                        <Icon size={18} />
                      </span>
                      <div className="feed-author-meta">
                        <div className="feed-author-line">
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
                        </div>
                        <span className="feed-time">
                          复盘日 {item.reviewDay} · {fmtClock(item.createdAt)}
                        </span>
                      </div>
                    </div>
                    {item.assetName && (
                      <Badge>
                        {item.assetName}
                        {item.symbol ? ` (${item.symbol})` : ""}
                      </Badge>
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
                            <span className="feed-metric-value">{m.value}</span>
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
                          <span key={`${src.label}-${i}`} className="feed-time">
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
          })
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
