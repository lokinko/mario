import * as Icons from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import * as ActivityApi from "../../api/activity";
import { Button, Callout, Input, Segmented, Table } from "../../components/ui";
import { HttpError } from "../../lib/transport";
import { useRequestGuard } from "../../lib/useRequestGuard";
import { currentSession } from "../../lib/webSession";
import {
  PriceCollection,
  PriceSummary,
  rightCols,
  shanghaiStamp,
} from "./PriceCollection";
import "./dashboard.css";
type View = "overview" | "users" | "prices";
const viewFromHash = (): View =>
  window.location.hash === "#users"
    ? "users"
    : window.location.hash === "#prices"
      ? "prices"
      : "overview";
const pageLabels: Record<string, string> = {
  watch: "买点观察",
  facts: "我的情况",
  evidence: "研究资料",
  review: "每日复盘",
  advisor: "问答",
  methodology: "投资方法论",
  settings: "设置",
};
function GrowthAndUsage({ data }: { data?: ActivityApi.UsageDashboard }) {
  const [W, H, top, bot] = [640, 160, 8, 1];
  const g = useMemo(() => {
    const days = [...(data?.registrations ?? [])].reverse(),
      added = days.reduce((s, d) => s + d.newUsers, 0),
      total = days.at(-1)?.totalUsers ?? 0,
      maxNew = Math.max(1, ...days.map((d) => d.newUsers)),
      maxTot = Math.max(1, ...days.map((d) => d.totalUsers)),
      step = W / Math.max(1, days.length),
      plot = H - top - bot,
      line = days
        .map(
          (d, i) =>
            `${(i + 0.5) * step},${top + plot * (1 - d.totalUsers / maxTot)}`,
        )
        .join(" ");
    return { days, added, total, maxNew, step, plot, line };
  }, [data?.registrations]);
  const { pages, max } = useMemo(() => {
    const sorted = [...(data?.pages ?? [])].sort(
      (a, b) => b.activeMinutes - a.activeMinutes,
    );
    return {
      pages: sorted,
      max: Math.max(1, ...sorted.map((p) => p.activeMinutes)),
    };
  }, [data?.pages]);
  return (
    <>
      <section className="panel usage-panel" aria-label="用户增长">
        <h2>用户增长</h2>
        <div className="growth-legend">
          <span className="growth-key growth-key-new">每日新注册</span>
          <span className="growth-key growth-key-total">
            累计账号 <strong>{data ? g.total : "—"}</strong>
          </span>
          <span>
            范围内新增 <strong>{data ? g.added : "—"}</strong>
          </span>
          <span>
            上线前已有 <strong>{data?.registeredBeforeTracking ?? "—"}</strong>
          </span>
        </div>
        {g.days.length > 0 && (
          <>
            <svg
              className="growth-chart"
              viewBox={`0 0 ${W} ${H}`}
              preserveAspectRatio="none"
              role="img"
              aria-label={`${g.days[0].date} 至 ${g.days.at(-1)?.date}，新注册 ${g.added} 个，累计账号 ${g.total} 个，其中上线前已有 ${data?.registeredBeforeTracking ?? 0} 个`}
            >
              <line
                className="growth-axis"
                x1={0}
                x2={W}
                y1={H - bot}
                y2={H - bot}
              />
              {g.days.map((d, i) => {
                const bh = (g.plot * d.newUsers) / g.maxNew;
                return (
                  <rect
                    key={d.date}
                    className="growth-bar"
                    x={i * g.step + g.step * 0.2}
                    y={H - bot - bh}
                    width={g.step * 0.6}
                    height={bh}
                  >
                    <title>{`${d.date}：新注册 ${d.newUsers}，累计 ${d.totalUsers}`}</title>
                  </rect>
                );
              })}
              <polyline className="growth-line" points={g.line} />
            </svg>
            <div className="growth-dates">
              <span>{g.days[0].date}</span>
              <span>{g.days.at(-1)?.date}</span>
            </div>
          </>
        )}
      </section>
      <section className="panel usage-panel" aria-label="功能使用">
        <h2>功能使用</h2>
        {data && !pages.length && (
          <p className="usage-empty">尚无页面活动记录</p>
        )}
        <ul className="feature-usage">
          {pages.map((p) => (
            <li key={p.page}>
              <span>{pageLabels[p.page] ?? p.page}</span>
              <span className="feature-usage-track">
                <span style={{ width: `${(p.activeMinutes / max) * 100}%` }} />
              </span>
              <span>
                {p.activeMinutes} 分钟 · {p.activeUsers} 人
              </span>
            </li>
          ))}
        </ul>
      </section>
    </>
  );
}
export function UsageDashboard() {
  const [days, setDays] = useState(30),
    [data, setData] = useState<ActivityApi.UsageDashboard>(),
    [loading, setLoading] = useState(true),
    [error, setError] = useState(""),
    [forbidden, setForbidden] = useState(false),
    [search, setSearch] = useState(""),
    [view, setView] = useState(viewFromHash),
    guard = useRequestGuard(),
    activeSession = useRef(currentSession());
  useEffect(() => {
    const sync = () => setView(viewFromHash());
    window.addEventListener("hashchange", sync);
    return () => window.removeEventListener("hashchange", sync);
  }, []);
  const open = (next: View) => {
    window.history.pushState(
      null,
      "",
      next === "overview"
        ? window.location.pathname + window.location.search
        : `#${next}`,
    );
    setView(next);
  };
  const load = useCallback(async () => {
    const current = guard.begin(),
      session = currentSession();
    if (activeSession.current !== session) setData(undefined);
    activeSession.current = session;
    setLoading(true);
    setError("");
    try {
      const result = await ActivityApi.getUsageDashboard(days);
      if (current() && currentSession() === session) {
        setData(result);
        setForbidden(false);
      }
    } catch (cause) {
      if (current()) {
        const denied =
          currentSession() !== session ||
          (cause instanceof HttpError &&
            (cause.status === 401 || cause.status === 403));
        if (denied) setData(undefined);
        setForbidden(denied);
        setError(
          cause instanceof Error ? cause.message : "统计加载失败，请重试",
        );
      }
    } finally {
      if (current()) setLoading(false);
    }
  }, [days, guard]);
  useEffect(() => {
    const expire = () => {
      guard.invalidate();
      setData(undefined);
      setLoading(false);
      setForbidden(true);
      setError("登录状态已失效，请返回 Mario 重新登录。");
    };
    const sync = () => {
      if (currentSession() !== activeSession.current) {
        setData(undefined);
        void load();
      }
    };
    const evs = [
      ["storage", sync],
      ["focus", sync],
      ["mario:session-expired", expire],
    ] as const;
    evs.forEach(([e, fn]) => window.addEventListener(e, fn));
    return () => evs.forEach(([e, fn]) => window.removeEventListener(e, fn));
  }, [load, guard]);
  useEffect(() => {
    void load();
    const timer = window.setInterval(() => {
      if (document.visibilityState === "visible") void load();
    }, 60000);
    return () => {
      clearInterval(timer);
      guard.invalidate();
    };
  }, [load, guard]);
  const display = data?.days === days ? data : undefined,
    users =
      display?.users.filter((r) =>
        r.email.toLowerCase().includes(search.trim().toLowerCase()),
      ) ?? [],
    stamp = (v: number | null) => shanghaiStamp(v, "范围内无活动");
  return (
    <main className="usage-dashboard">
      <header className="usage-heading">
        <div>
          <a href={import.meta.env.BASE_URL}>
            <Icons.ArrowLeft size={14} />
            返回 Mario
          </a>
          <h1>
            <Icons.Activity aria-hidden="true" />
            运行看板
          </h1>
        </div>
        <div className="usage-heading-actions">
          {forbidden ? null : view === "overview" ? (
            <>
              <Button
                icon={<Icons.Users size={15} />}
                onClick={() => open("users")}
              >
                用户活跃明细
              </Button>
              <Button
                icon={<Icons.ListChecks size={15} />}
                onClick={() => open("prices")}
              >
                价格采集明细
              </Button>
            </>
          ) : (
            <Button
              icon={<Icons.LayoutDashboard size={15} />}
              onClick={() => open("overview")}
            >
              返回总览
            </Button>
          )}
          <Button
            icon={<Icons.RefreshCw size={15} />}
            loading={loading}
            onClick={() => void load()}
          >
            刷新数据
          </Button>
        </div>
      </header>
      {error && (
        <Callout
          tone="danger"
          title={forbidden ? "无权查看全站统计" : "看板刷新失败"}
        >
          {error}
          {forbidden && (
            <p>请返回 Mario，在设置中切换到超级账户后重新打开此页。</p>
          )}
        </Callout>
      )}
      {!forbidden && (
        <>
          {view === "overview" && (
            <section className="usage-metrics" aria-label="活跃度概览">
              {(
                [
                  ["注册账号", display?.totalUsers, "当前账号总数"],
                  ["日活跃用户", display?.dailyActive, "今天"],
                  ["周活跃用户", display?.weeklyActive, "含今天最近 7 天"],
                  ["月活跃用户", display?.monthlyActive, "含今天最近 30 天"],
                ] as const
              ).map(([label, value, hint]) => (
                <article key={label}>
                  <span>{label}</span>
                  <strong>{value ?? "—"}</strong>
                  <small>{hint}</small>
                </article>
              ))}
            </section>
          )}
          {view !== "prices" && (
            <div className="usage-toolbar">
              <Segmented
                aria-label="统计范围"
                value={days}
                options={[7, 30, 90].map((v) => ({
                  label: `近 ${v} 天`,
                  value: v,
                }))}
                onChange={(v) => setDays(Number(v))}
              />
              <span>
                {display
                  ? `更新于 ${stamp(display.generatedAt)}`
                  : "等待统计数据"}
              </span>
            </div>
          )}
          {view === "overview" && (
            <>
              <GrowthAndUsage data={display} />
              <PriceSummary
                data={display?.marketPrices}
                onOpenDetail={() => open("prices")}
              />
            </>
          )}
          {view === "users" && (
            <>
              <section className="panel usage-panel">
                <h2>每日活跃</h2>
                <Table
                  size="small"
                  loading={loading}
                  rowKey="date"
                  dataSource={display?.daily ?? []}
                  pagination={{ pageSize: 10, showSizeChanger: false }}
                  scroll={{ x: 460 }}
                  columns={[
                    { title: "日期（北京时间）", dataIndex: "date" },
                    ...rightCols([
                      ["活跃用户", "activeUsers"],
                      ["活跃分钟", "activeMinutes"],
                    ] as const),
                  ]}
                />
              </section>
              <section className="panel usage-panel">
                <div className="usage-table-heading">
                  <h2>用户活跃明细</h2>
                  <Input
                    type="search"
                    aria-label="搜索用户邮箱"
                    placeholder="搜索用户邮箱"
                    allowClear
                    value={search}
                    onChange={(e) => setSearch(e.target.value)}
                  />
                </div>
                <Table
                  size="small"
                  loading={loading}
                  rowKey="userId"
                  dataSource={users}
                  pagination={{ pageSize: 10, showSizeChanger: false }}
                  scroll={{ x: 680 }}
                  locale={{ emptyText: "暂无符合条件的账号" }}
                  columns={[
                    { title: "账号邮箱", dataIndex: "email" },
                    {
                      title: "最近活动（范围内）",
                      dataIndex: "lastSeen",
                      render: stamp,
                    },
                    {
                      title: "活跃天数",
                      dataIndex: "activeDays",
                      align: "right",
                      sorter: (a, b) => a.activeDays - b.activeDays,
                    },
                    {
                      title: "活跃分钟",
                      dataIndex: "activeMinutes",
                      align: "right",
                      sorter: (a, b) => a.activeMinutes - b.activeMinutes,
                    },
                  ]}
                />
              </section>
            </>
          )}
          {view === "prices" && (
            <PriceCollection data={display?.marketPrices} loading={loading} />
          )}
        </>
      )}
    </main>
  );
}
