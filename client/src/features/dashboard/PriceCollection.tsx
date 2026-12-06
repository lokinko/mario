import { useState } from "react";
import type * as ActivityApi from "../../api/activity";
import { Act, Button, Input, Segmented, Sel, Table } from "../../components/ui";
type Row = ActivityApi.PriceCollectionDashboard["rows"][number];
const statusOrder = ["success", "failed", "pending", "lagging"] as const;
type Status = (typeof statusOrder)[number];
const statuses: Record<Status | "inactive", string> = {
  success: "今日成功",
  failed: "获取失败",
  pending: "等待更新",
  lagging: "价格滞后",
  inactive: "停止跟踪",
};
const issues: Record<string, string> = {
  fetch_in_progress: "正在获取",
  fetch_interrupted: "采集中断，等待自动重试",
  source_failed: "来源获取失败，保留已有数据",
  history_pending: "等待首次回补",
  backfill_pending: "旧五年缓存，等待十年回补",
  latest_close_lagging: "落后于交易日参考，可能停牌或来源延迟",
  close_check_pending: "收盘截止已变化，等待本轮检查",
  today_pending: "今天尚未完成获取",
  missing_close_values: "部分日期缺少原价或前复权值",
  short_history: "历史不足十年，请核对上市时间与来源覆盖",
  trading_calendar_pending: "交易日参考尚未就绪，暂不判断滞后",
  tracking_inactive: "近 48 小时无持仓或观察登记，已停止刷新，保留已有价格",
};
const markets: Record<Row["market"], string> = {
  cn: "A股",
  hk: "港股",
  us: "美股",
  other: "其他市场",
};
const groups: Record<string, string> = {
  csi300: "沪深300成分",
  "cn-stock": "其他A股",
  "cn-fund": "A股基金/ETF",
  "hk-stock": "港股",
  "hk-fund": "港股基金/ETF",
  "us-stock": "美股",
  "us-fund": "美股ETF",
  "other-stock": "其他市场",
  "other-fund": "其他市场基金",
  reference: "交易日参考指数",
};
const groupOrder = Object.keys(groups);
const groupOf = (r: Row) =>
  r.scope === "other"
    ? `${r.market}-${["FUND", "ETF", "MUTUALFUND"].includes(r.instrumentType) ? "fund" : "stock"}`
    : r.scope;
export const shanghaiStamp = (v: number | null, empty = "尚无记录") =>
  v === null
    ? empty
    : new Date(v * 1000).toLocaleString("zh-CN", {
        timeZone: "Asia/Shanghai",
        hour12: false,
      });
export const rightCols = <K extends string>(
  pairs: readonly (readonly [string, K])[],
) =>
  pairs.map(([title, dataIndex]) => ({
    title,
    dataIndex,
    align: "right" as const,
  }));
const counts = (d: ActivityApi.PriceCollectionDay): Record<Status, number> => ({
  success: d.successful,
  failed: d.failed,
  pending: d.pending,
  lagging: d.lagging,
});
const StatusBar = ({
  day,
  label,
}: {
  day: ActivityApi.PriceCollectionDay;
  label: string;
}) => {
  const v = counts(day);
  return (
    <div
      className="price-status-bar"
      role="img"
      aria-label={`${label}：${statusOrder.map((s) => `${statuses[s]} ${v[s]}`).join("，")}`}
    >
      {statusOrder.map(
        (s) =>
          v[s] > 0 && (
            <span
              key={s}
              className={`price-status-${s}`}
              style={{ flexGrow: v[s] }}
            />
          ),
      )}
    </div>
  );
};
const StatusLabel = ({ status }: { status: string }) => (
  <span className={`price-status-label price-status-${status}`}>
    {statuses[status as Status] ?? status}
  </span>
);
function groupCounts(rows: Row[]) {
  const m = new Map<
    string,
    Record<Status | "tracked" | "inactive", number> & { key: string }
  >();
  for (const r of rows) {
    const key = groupOf(r);
    const e = m.get(key) ?? {
      key,
      tracked: 0,
      success: 0,
      failed: 0,
      pending: 0,
      lagging: 0,
      inactive: 0,
    };
    if (r.tracked) {
      e.tracked += 1;
      if (statusOrder.includes(r.status as Status)) e[r.status as Status] += 1;
    } else e.inactive += 1;
    m.set(key, e);
  }
  return [...m.values()].sort(
    (a, b) => groupOrder.indexOf(a.key) - groupOrder.indexOf(b.key),
  );
}
function PriceOverview(p: {
  data?: ActivityApi.PriceCollectionDashboard;
  status?: Status | null;
  onToggle?: (s: Status) => void;
}) {
  const { data, status, onToggle } = p,
    sum = data && counts(data.summary),
    grouped = groupCounts(data?.rows ?? []);
  return (
    <>
      {data && !data.universe && (
        <p className="price-collection-alert">
          尚未取得有效的300只成分表，等待后台获取
        </p>
      )}
      {data?.universeError && (
        <p className="price-collection-alert" role="status">
          成分表获取异常：{data.universeError}。保留上次范围；最近尝试{" "}
          {shanghaiStamp(data.universeAttemptedAt)}。
        </p>
      )}
      <div className="price-status-overview">
        {data && <StatusBar day={data.summary} label="今日价格状态分布" />}
        <div
          className="price-status-legend"
          role={onToggle ? "group" : undefined}
          aria-label="价格状态图例"
        >
          {statusOrder.map((k) => {
            const inner = (
              <>
                <StatusLabel status={k} />
                <strong>{sum?.[k] ?? "—"}</strong>
              </>
            );
            return onToggle ? (
              <Act key={k} aria-pressed={status === k} on={() => onToggle(k)}>
                {inner}
              </Act>
            ) : (
              <div key={k}>{inner}</div>
            );
          })}
        </div>
      </div>
      {onToggle && <h3>维护范围</h3>}
      <Table
        size="small"
        rowKey="key"
        aria-label="价格维护范围"
        dataSource={grouped}
        pagination={false}
        scroll={{ x: 640 }}
        locale={{ emptyText: "尚无维护中的证券" }}
        columns={[
          {
            title: "维护范围",
            dataIndex: "key",
            render: (k: string) => groups[k] ?? k,
          },
          ...rightCols([
            ["跟踪中", "tracked"],
            ["成功", "success"],
            ["失败", "failed"],
            ["待更新", "pending"],
            ["滞后", "lagging"],
            ["停止跟踪", "inactive"],
          ] as const),
        ]}
      />
    </>
  );
}
export const PriceSummary = (p: {
  data?: ActivityApi.PriceCollectionDashboard;
  onOpenDetail: () => void;
}) => (
  <section className="panel usage-panel" aria-label="公共价格采集概况">
    <div className="usage-table-heading">
      <h2>公共价格 · 十年日线采集</h2>
      <Button onClick={p.onOpenDetail}>查看明细</Button>
    </div>
    <PriceOverview data={p.data} />
  </section>
);
export function PriceCollection({
  data,
  loading,
}: {
  data?: ActivityApi.PriceCollectionDashboard;
  loading: boolean;
}) {
  const [filter, setFilter] = useState("all"),
    [status, setStatus] = useState<Status | null>(null),
    [group, setGroup] = useState("all"),
    [search, setSearch] = useState(""),
    needle = search.trim().toLowerCase(),
    rows = data?.rows.filter(
      (r) =>
        (filter === "all" ||
          r.status !== "success" ||
          r.issueCodes.includes("missing_close_values")) &&
        (!status || r.status === status) &&
        (group === "all" || groupOf(r) === group) &&
        `${r.symbol} ${r.name}`.toLowerCase().includes(needle),
    );
  return (
    <section className="panel usage-panel" aria-label="公共价格采集">
      <h2>公共价格 · 十年日线采集</h2>
      <PriceOverview
        data={data}
        status={status}
        onToggle={(k) => setStatus(status === k ? null : k)}
      />
      <div className="usage-table-heading">
        <Segmented
          aria-label="价格状态筛选"
          value={filter}
          options={[
            { label: "全部证券", value: "all" },
            { label: "异常与待获取", value: "issues" },
          ]}
          onChange={setFilter}
        />
        <Sel
          label="维护范围筛选"
          c="ui-select"
          style={{ minWidth: 160 }}
          v={group}
          on={setGroup}
          opts={[
            ["all", "全部范围"],
            ...groupCounts(data?.rows ?? []).map(
              ({ key }) => [key, groups[key] ?? key] as const,
            ),
          ]}
        />
        <Input
          type="search"
          aria-label="搜索价格证券"
          placeholder="搜索证券名称或代码"
          allowClear
          value={search}
          onChange={(e) => setSearch(e.target.value)}
        />
      </div>
      <Table
        size="small"
        loading={loading}
        rowKey="symbol"
        dataSource={rows ?? []}
        pagination={{ pageSize: 10, showSizeChanger: false }}
        scroll={{ x: 1320 }}
        locale={{ emptyText: "暂无符合条件的采集记录" }}
        columns={[
          {
            title: "证券",
            key: "security",
            render: (_, r: Row) => (
              <>
                {r.name || r.symbol}
                <br />
                <small>
                  {[
                    r.name ? r.symbol : null,
                    markets[r.market],
                    r.instrumentType,
                    r.currency,
                  ]
                    .filter(Boolean)
                    .join(" · ")}
                </small>
              </>
            ),
          },
          {
            title: "维护范围",
            key: "group",
            render: (_, r: Row) => groups[groupOf(r)] ?? groupOf(r),
          },
          {
            title: "当前状态",
            dataIndex: "status",
            render: (v: string) => <StatusLabel status={v} />,
          },
          {
            title: "实际价格区间",
            key: "coverage",
            width: 210,
            render: (_, r: Row) =>
              r.firstOn ? (
                <span
                  className="price-coverage"
                  title={`${r.bars} 条日线 · ${r.provider}`}
                >
                  {r.firstOn} 至 {r.latestOn}
                </span>
              ) : (
                "尚无价格"
              ),
          },
          {
            title: "最近尝试（北京时间）",
            dataIndex: "attemptedAt",
            render: (v: number | null) => shanghaiStamp(v),
          },
          {
            title: "最近成功（北京时间）",
            dataIndex: "succeededAt",
            render: (v: number | null) => shanghaiStamp(v),
          },
          {
            title: "异常与覆盖说明",
            key: "issues",
            width: 330,
            render: (_, r: Row) => (
              <>
                {r.error && <p>{r.error}</p>}
                {r.issueCodes.map((c) => (
                  <div key={c}>{issues[c] ?? c}</div>
                ))}
                {!r.error && !r.issueCodes.length ? "无异常" : null}
              </>
            ),
          },
        ]}
      />
      <h3>每日采集结果</h3>
      <Table
        size="small"
        loading={loading}
        rowKey="date"
        dataSource={data?.daily ?? []}
        pagination={{ pageSize: 7, showSizeChanger: false }}
        scroll={{ x: 820 }}
        locale={{ emptyText: "启用后开始记录，不追溯补造过去的成功状态" }}
        columns={[
          { title: "日期（北京时间）", dataIndex: "date" },
          {
            title: "状态分布",
            key: "distribution",
            width: 220,
            render: (_, d: ActivityApi.PriceCollectionDay) => (
              <StatusBar day={d} label={`${d.date} 价格状态分布`} />
            ),
          },
          ...rightCols([
            ["跟踪证券", "expected"],
            ["成功", "successful"],
            ["失败", "failed"],
            ["待获取", "pending"],
            ["滞后", "lagging"],
          ] as const),
        ]}
      />
    </section>
  );
}
