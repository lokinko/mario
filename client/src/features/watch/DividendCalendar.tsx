import { ChevronLeft, ChevronRight } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import * as WatchApi from "../../api/watch";
import {
  Act,
  Button,
  Callout,
  PageHeader,
  Segmented,
} from "../../components/ui";
import { formatNumber } from "../../lib/format";
import { useRequestGuard } from "../../lib/useRequestGuard";
import "./watch.css";
const stages: Record<WatchApi.DividendPlanStage, string> = {
  preannounced: "预披露",
  proposed: "董事会预案",
  approved: "已获批准，日期待定",
  scheduled: "已公布实施安排",
  cancelled: "已取消",
  no_distribution: "不分配",
  unknown: "进度待核实",
};
const scopes: { value: WatchApi.DividendCalendarScope; label: string }[] = [
  { value: "all", label: "公共目录＋我的自选" },
  { value: "favorites", label: "仅我的自选" },
  { value: "public", label: "仅公共目录" },
];
const dates = ({ plan: p }: WatchApi.DividendCalendarEntry) =>
  (
    [
      [p.recordDate, "登记", "record"],
      [p.exDate, "除息", "ex"],
      [p.paymentDate, "派息", "payment"],
    ] as const
  ).flatMap(([date, label, kind]) => (date ? [{ date, label, kind }] : []));
const addDays = (day: string, n: number) => {
  const d = new Date(`${day}T00:00:00Z`);
  d.setUTCDate(d.getUTCDate() + n);
  return d.toISOString().slice(0, 10);
};
const rangeTitle = (s: string, e: string) => {
  const [y1, m1, d1] = s.split("-").map(Number),
    [y2, m2, d2] = e.split("-").map(Number);
  return `${y1}年${m1}月${d1}日 – ${y2 === y1 ? "" : `${y2}年`}${m2}月${d2}日`;
};
function PlanCard({
  row,
  onAsk,
  onInspectWatch,
}: {
  row: WatchApi.DividendCalendarEntry;
  onAsk?: (q: string) => void;
  onInspectWatch?: (symbol: string, personal: boolean) => void;
}) {
  const { plan: p } = row;
  const badges = [
    p.stage !== "scheduled" && stages[p.stage],
    p.issues.includes("invalid_dates") && "日期待核对",
    p.issues.includes("invalid_amount") && "金额待核对",
    row.personal && "自选",
  ].filter(Boolean) as string[];
  return (
    <article className="dividend-plan-card">
      <div className="dividend-plan-heading">
        <h3>
          {row.name} <small>{row.symbol}</small>
        </h3>
        <span className="dividend-plan-badges">
          {badges.map((b) => (
            <span key={b} className="badge">
              {b}
            </span>
          ))}
        </span>
      </div>
      <div className="dividend-plan-amount">
        每 10 股税前现金：
        <strong>
          {p.cashPerTen === null
            ? "未披露"
            : `${formatNumber(p.cashPerTen, 4)} 元`}
        </strong>
        {p.bonusPerTen && Number(p.bonusPerTen) > 0 && (
          <span> · 送 {p.bonusPerTen} 股</span>
        )}
        {p.transferPerTen && Number(p.transferPerTen) > 0 && (
          <span> · 转增 {p.transferPerTen} 股</span>
        )}
      </div>
      {p.cashPerTen === null && p.profile && <p>{p.profile}</p>}
      {p.stage === "scheduled" && (
        <dl className="dividend-plan-dates">
          {[
            ["股权登记日", p.recordDate ?? "未提供"],
            ["除权除息日", p.exDate ?? "未提供"],
            ["派息日", p.paymentDate ?? "来源未提供"],
          ].map(([k, v]) => (
            <div key={k}>
              <dt>{k}</dt>
              <dd>{v}</dd>
            </div>
          ))}
        </dl>
      )}
      <div className="dividend-plan-meta">
        <span>
          资料获取于{" "}
          {row.fetchedAt
            ? new Date(row.fetchedAt).toLocaleString("zh-CN", {
                timeZone: "Asia/Shanghai",
              })
            : "尚未获取"}
        </span>
        <div className="dividend-plan-links">
          {onInspectWatch && (
            <Act
              c="text-button"
              on={() => onInspectWatch(row.symbol, row.personal)}
            >
              查看观察
            </Act>
          )}
          {onAsk && (
            <Act
              c="text-button"
              on={() =>
                onAsk(
                  `请研究${row.name}（${row.symbol}）本次分红计划（${p.profile || `每 10 股税前 ${p.cashPerTen ?? "待核实"} 元`}，股权登记日 ${p.recordDate ?? "待定"}，除权除息日 ${p.exDate ?? "待定"}）。请核对最新公告、分红可持续性以及对我当前组合与观察计划的影响。`,
                )
              }
            >
              问 AI 分红
            </Act>
          )}
          {p.sources[0] && (
            <a href={p.sources[0]} target="_blank" rel="noreferrer">
              分红计划来源 ↗
            </a>
          )}
        </div>
      </div>
    </article>
  );
}
export function DividendCalendar({
  onAsk,
  onInspectWatch,
  embedded = false,
  active = true,
}: {
  onAsk?: (q: string) => void;
  onInspectWatch?: (symbol: string, personal: boolean) => void;
  embedded?: boolean;
  active?: boolean;
} = {}) {
  const [scope, setScope] = useState<WatchApi.DividendCalendarScope>("all"),
    [from, setFrom] = useState(""),
    [selected, setSelected] = useState<string | null>(null),
    [state, setState] = useState<{
      key: string;
      board?: WatchApi.DividendCalendarBoard;
      error?: string;
    }>({ key: "" });
  const key = `${scope}:${from}`,
    board = state.key === key ? state.board : undefined,
    error = state.key === key ? (state.error ?? "") : "",
    navStart = from || state.board?.start,
    guard = useRequestGuard();
  const load = async () => {
    const cur = guard.begin();
    setState((s) => (s.key === key ? { ...s, error: "" } : s));
    try {
      const next = await WatchApi.getDividendCalendar(scope, from);
      if (cur()) setState({ key, board: next });
    } catch (e) {
      if (cur()) setState((s) => ({ ...s, key, error: String(e) }));
    }
  };
  useEffect(() => {
    void load();
    return () => guard.invalidate();
  }, [scope, from]);
  useEffect(() => {
    if (!active) return;
    const t = window.setInterval(() => {
      if (document.visibilityState === "visible") void load();
    }, 30000);
    return () => window.clearInterval(t);
  }, [active, scope, from]);
  const eventsByDay = useMemo(() => {
    const map = new Map<
      string,
      {
        date: string;
        label: string;
        kind: string;
        row: WatchApi.DividendCalendarEntry;
      }[]
    >();
    for (const row of board?.entries ?? [])
      for (const item of dates(row)) {
        const list = map.get(item.date) ?? [];
        list.push({ ...item, row });
        map.set(item.date, list);
      }
    return map;
  }, [board]);
  const days = board
    ? Array.from({ length: 30 }, (_, i) => addDays(board.start, i))
    : [];
  const offset = board
    ? (new Date(`${board.start}T00:00:00Z`).getUTCDay() + 6) % 7
    : 0;
  const relevant =
    board?.entries.filter(
      (r) => !selected || dates(r).some((x) => x.date === selected),
    ) ?? [];
  return (
    <div
      className={
        embedded ? "dividend-calendar-embedded" : "page dividend-calendar-page"
      }
      data-presentation
    >
      {!embedded && <PageHeader title="分红日历" />}
      <div className="dividend-calendar">
        <div className="dividend-calendar-toolbar">
          {navStart && (
            <div className="dividend-calendar-navigation">
              <Button
                disabled={!from}
                onClick={() => {
                  setFrom("");
                  setSelected(null);
                }}
              >
                今天
              </Button>
              {(
                [
                  [-30, "前30天", ChevronLeft],
                  [30, "后30天", ChevronRight],
                ] as const
              ).map(([delta, label, Icon]) => (
                <Button
                  key={label}
                  type="text"
                  aria-label={label}
                  title={label}
                  icon={<Icon size={18} />}
                  onClick={() => {
                    setFrom((d) => addDays(d || navStart, delta));
                    setSelected(null);
                  }}
                />
              ))}
              <h2>
                {rangeTitle(navStart, board?.end ?? addDays(navStart, 29))}
              </h2>
            </div>
          )}
          <Segmented
            aria-label="分红日历范围"
            value={scope}
            options={scopes}
            onChange={(v) => {
              setScope(v);
              setSelected(null);
            }}
          />
        </div>
        {error && (
          <Callout tone="danger">
            {error}
            <Button onClick={() => void load()}>重新读取日历</Button>
          </Callout>
        )}
        {!board && !error && <p role="status">正在读取分红日历…</p>}
        {board && (
          <>
            <section className="panel dividend-calendar-board">
              <div
                className="dividend-calendar-grid"
                aria-label={from ? "当前30天分红日期" : "未来30天分红日期"}
              >
                {["一", "二", "三", "四", "五", "六", "日"].map((d) => (
                  <span key={d} className="dividend-calendar-weekday">
                    {d}
                  </span>
                ))}
                {Array.from({ length: offset }, (_, i) => (
                  <span key={`e-${i}`} aria-hidden="true" />
                ))}
                {days.map((day) => {
                  const evs = eventsByDay.get(day) ?? [];
                  return (
                    <Act
                      key={day}
                      label={`${day}，${evs.length}项安排`}
                      aria-pressed={selected === day}
                      c={`dividend-calendar-day ${day === board.asOf ? "is-today" : ""}`}
                      on={() => setSelected(selected === day ? null : day)}
                    >
                      <span className="dividend-calendar-date">
                        {day.slice(5).replace("-", "/")}
                      </span>
                      {evs.slice(0, 2).map((ev) => (
                        <span
                          key={`${ev.row.plan.id}:${ev.kind}`}
                          className={`dividend-calendar-event event-${ev.kind}`}
                        >
                          {ev.label} · {ev.row.name}
                        </span>
                      ))}
                      {evs.length > 2 && (
                        <small className="dividend-calendar-more">
                          还有 {evs.length - 2} 项
                        </small>
                      )}
                      {evs.length > 0 && (
                        <span
                          className="dividend-calendar-dots"
                          aria-hidden="true"
                        >
                          {evs.slice(0, 3).map((ev) => (
                            <i
                              key={`${ev.row.plan.id}:${ev.kind}:d`}
                              className={`dot-${ev.kind}`}
                            />
                          ))}
                          {evs.length > 3 && <b>+{evs.length - 3}</b>}
                        </span>
                      )}
                    </Act>
                  );
                })}
              </div>
            </section>
            <div className="dividend-calendar-section-heading">
              <h3>
                {selected
                  ? `${selected} 的安排`
                  : from
                    ? `${rangeTitle(board.start, board.end)} 已公布的安排`
                    : "未来30天已公布的安排"}
              </h3>
              {selected && (
                <Button onClick={() => setSelected(null)}>查看全部日期</Button>
              )}
            </div>
            {!relevant.length ? (
              <p className="panel dividend-calendar-empty">
                {selected
                  ? "当天暂无已获取的确定安排。"
                  : `当前已获取资料中，${from ? "该30天内" : "未来30天"}暂无已公布日期的分红安排。`}
              </p>
            ) : (
              <div className="dividend-plan-grid">
                {relevant.map((row) => (
                  <PlanCard
                    key={row.plan.id}
                    row={row}
                    onAsk={onAsk}
                    onInspectWatch={onInspectWatch}
                  />
                ))}
              </div>
            )}
          </>
        )}
      </div>
    </div>
  );
}
