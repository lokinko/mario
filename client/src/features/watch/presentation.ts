import type * as WatchApi from "../../api/watch";
import { formatNumber, formatSigned } from "../../lib/format";
export const referenceLabels = { lower: "下轨", middle: "中轨", upper: "上轨" };
export const bandRuleLabel = (r: WatchApi.BandRule) => {
  const ref = referenceLabels[r.reference],
    pct = r.offsetBps / 100;
  return r.mode === "near"
    ? `${ref} ±${pct}%`
    : `${r.mode === "at_or_below" ? "不高于" : "不低于"}${ref}${pct ? `的 ${100 + pct}%` : ""}`;
};
export const rulesSummary = (r: WatchApi.WatchRules) =>
  `TTM税前股息率至少${r.minYieldBps / 100}%，日线BOLL(20,2)${bandRuleLabel(r.daily)}，周线BOLL(20,2)${bandRuleLabel(r.weekly)}`;
export function percentBps(value: string): number | null {
  const s = value.trim();
  if (!/^-?\d+(?:\.\d{1,2})?$/.test(s)) return null;
  const [w, f = ""] = s.replace(/^-/, "").split(".");
  const bps = Number(w) * 100 + Number(f.padEnd(2, "0"));
  return Number.isSafeInteger(bps) ? (s.startsWith("-") ? -bps : bps) : null;
}
export const statuses: Record<WatchApi.WatchStatus, string> = {
  attention: "进入关注区间",
  waiting: "继续等待",
  incomplete: "待补齐数据",
};
export const issueLabels: Record<WatchApi.WatchIssue, string> = {
  price_unavailable: "该交易日收盘价缺失",
  daily_history_incomplete: "日线历史不足或存在缺口",
  weekly_history_incomplete: "周线历史不足或存在缺口",
  dividend_unavailable: "已实施分红数据暂不可用",
  non_positive_band: "所选参考轨不为正，无法计算观察条件",
};
export const number = (v: number | null | undefined, suffix = "") =>
  v == null ? "—" : `${formatNumber(v, 2, true)}${suffix}`;
export const distance = (v: number | null | undefined) =>
  v == null ? "—" : `${formatSigned(v)}%`;
export const canonical = (v: string) =>
  v.trim().toUpperCase().replace(/\.SH$/, ".SS");
export interface WatchDisplayRow extends WatchApi.WatchMarketRow {
  company: { symbol: string; name: string };
  watch?: WatchApi.WatchRow;
}
export const displayWatch = (watch: WatchApi.WatchRow): WatchDisplayRow => ({
  ...watch,
  company: watch.entry,
  watch,
});
export const checks = (row: WatchApi.WatchMarketRow) => [
  row.latest?.yieldMatchesRule ?? null,
  row.latest?.daily?.distancePct == null ? null : row.latest.daily.matchesRule,
  row.latest?.weekly?.distancePct == null
    ? null
    : row.latest.weekly.matchesRule,
];
export const sortOptions = {
  default: "变化与达标优先",
  yield: "股息率从高到低",
  "yield-asc": "股息率从低到高",
  "price-asc": "收盘价从低到高",
  "price-desc": "收盘价从高到低",
  daily: "距日线参考轨从近到远",
  "daily-far": "距日线参考轨从远到近",
  weekly: "距周线参考轨从近到远",
  "weekly-far": "距周线参考轨从远到近",
  name: "公司名称",
} as const;
export type WatchSort = keyof typeof sortOptions;
const dist = (k: "daily" | "weekly") => (r: WatchDisplayRow) =>
  Math.abs(r.latest?.[k]?.distancePct ?? NaN);
const metrics: Record<
  Exclude<WatchSort, "default" | "name">,
  [(r: WatchDisplayRow) => number | null | undefined, 1 | -1]
> = {
  yield: [(r) => r.latest?.yieldPct, -1],
  "yield-asc": [(r) => r.latest?.yieldPct, 1],
  "price-asc": [(r) => r.latest?.price, 1],
  "price-desc": [(r) => r.latest?.price, -1],
  daily: [dist("daily"), 1],
  "daily-far": [dist("daily"), -1],
  weekly: [dist("weekly"), 1],
  "weekly-far": [dist("weekly"), -1],
};
const cmpNum = (
  a: number | null | undefined,
  b: number | null | undefined,
  dir: 1 | -1,
) =>
  a == null || !Number.isFinite(a)
    ? b == null || !Number.isFinite(b)
      ? 0
      : 1
    : b == null || !Number.isFinite(b)
      ? -1
      : dir * (a - b);
export function selectRows(
  rows: WatchDisplayRow[],
  query: string,
  sort: WatchSort,
  held: Set<string>,
  ownership: string,
) {
  const term = query.trim().toLocaleLowerCase();
  const rank = (r: WatchDisplayRow) =>
    r.watch?.alert ? -4 : -checks(r).filter((m) => m === true).length;
  return rows
    .filter(
      (r) =>
        (!term ||
          `${r.company.name} ${r.company.symbol} ${r.watch?.entry.thesis ?? ""}`
            .toLocaleLowerCase()
            .includes(term)) &&
        (ownership === "all" ||
          held.has(r.company.symbol) === (ownership === "held")),
    )
    .sort((a, b) => {
      const pin =
        Number(Boolean(b.watch?.entry.pinned)) -
        Number(Boolean(a.watch?.entry.pinned));
      if (pin) return pin;
      const sym = a.company.symbol.localeCompare(b.company.symbol);
      if (sort === "name")
        return a.company.name.localeCompare(b.company.name, "zh-CN") || sym;
      if (sort === "default") return rank(a) - rank(b) || sym;
      const [val, dir] = metrics[sort];
      return cmpNum(val(a), val(b), dir) || sym;
    });
}
