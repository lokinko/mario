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
  default: "未读与达标优先",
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
export interface WatchCriteria {
  query: string;
  ownership: string;
  met: string;
  fundamentals: Fundamental[];
}
export const defaultCriteria: WatchCriteria = {
  query: "",
  ownership: "all",
  met: "all",
  fundamentals: [],
};

export function selectRows(
  rows: WatchDisplayRow[],
  { query, ownership, met }: WatchCriteria,
  held: Set<string>,
  sort?: WatchSort,
) {
  const term = canonical(query).toLocaleLowerCase();
  const filtered = rows.filter(
    (r) =>
      matchesMet(r, met) &&
      (!term ||
        `${r.company.name} ${r.company.symbol} ${r.watch?.entry.thesis ?? ""}`
          .toLocaleLowerCase()
          .includes(term)) &&
      (ownership === "all" ||
        held.has(canonical(r.company.symbol)) === (ownership === "held")),
  );
  if (!sort) return filtered;
  const rank = (r: WatchDisplayRow) => (dataWarning(r) ? 1 : -countMet(r));
  return filtered.sort((a, b) => {
    const pin =
      Number(Boolean(b.watch?.entry.pinned)) -
      Number(Boolean(a.watch?.entry.pinned));
    if (pin) return pin;
    const sym = a.company.symbol.localeCompare(b.company.symbol);
    if (sort === "name")
      return a.company.name.localeCompare(b.company.name, "zh-CN") || sym;
    if (sort === "default")
      return (
        Number(!!b.watch?.alert) - Number(!!a.watch?.alert) ||
        rank(a) - rank(b) ||
        cmpNum(a.latest?.yieldPct, b.latest?.yieldPct, -1) ||
        sym
      );
    const [val, dir] = metrics[sort];
    return cmpNum(val(a), val(b), dir) || sym;
  });
}

export const fundamentalOptions = {
  continuousDividends: "连续 5 年现金分红",
  profitable: "连续 3 年扣非盈利",
  roePassed: "3 年平均 ROE ≥ 10%",
} as const;
export type Fundamental = keyof typeof fundamentalOptions;
export const fundamentalKeys = Object.keys(fundamentalOptions) as Fundamental[];
export const conditionNames = ["股息率", "日线", "周线"] as const;

export function dataWarning(row: WatchApi.WatchMarketRow) {
  if (row.refreshFailed)
    return row.latest ? "检查失败，保留上次结果" : "检查失败，暂无结果";
  if (!row.latest) return "等待首次检查";
  if (
    row.latest.status === "incomplete" ||
    row.latest.issues.length ||
    checks(row).includes(null)
  )
    return (
      row.latest.issues.map((i) => issueLabels[i]).join("、") || "数据待补齐"
    );
  const ref = row.screen?.referenceDay;
  if (!ref) return "交易日待核实";
  if (row.latest.observedOn !== ref) return "行情待更新 · 基准 " + ref;
  return "";
}

export const countMet = (row: WatchApi.WatchMarketRow) =>
  checks(row).filter((m) => m === true).length;
export const matchesRules = (a: WatchApi.WatchRules, b: WatchApi.WatchRules) =>
  a.minYieldBps === b.minYieldBps &&
  (["daily", "weekly"] as const).every(
    (k) =>
      a[k].mode === b[k].mode &&
      a[k].offsetBps === b[k].offsetBps &&
      a[k].reference === b[k].reference,
  );

export function changeLabel(row: WatchApi.WatchRow) {
  const prev = row.previousClose;
  if (dataWarning(row)) {
    const last =
      row.latest &&
      row.latest.status !== "incomplete" &&
      !row.latest.issues.length &&
      !checks(row).includes(null)
        ? { day: row.latest.observedOn, checks: checks(row) }
        : prev;
    if (last)
      return (
        "上次有效 " +
        last.day +
        " · " +
        (last.checks.every(Boolean)
          ? "三项满足"
          : last.checks.filter(Boolean).length + " / 3 达标")
      );
    return "";
  }
  if (!prev) return "首次有效观察";
  const current = checks(row);
  const diff = conditionNames.flatMap((name, i) =>
    prev.checks[i] === current[i]
      ? []
      : [name + (current[i] ? "达标" : "不再达标")],
  );
  const before = prev.checks.every(Boolean),
    now = current.every(Boolean);
  const label = now
    ? before
      ? "持续满足"
      : "新进入"
    : before
      ? "已退出"
      : diff.length
        ? "条件变化"
        : "继续等待";
  return [label, ...diff].join(" · ");
}
export function gapLabel(row: WatchApi.WatchMarketRow) {
  const gap = row.screen?.gap;
  if (!gap || dataWarning(row)) return "";
  const name = { yield: "股息率", daily: "日线", weekly: "周线" }[
    gap.condition
  ];
  if (gap.changePct == null || gap.boundary == null)
    return name + "暂无有效参考价";
  const delta = Math.abs(gap.changePct);
  const amount = delta > 0 && delta < 0.01 ? "<0.01" : number(delta);
  const direction = gap.changePct < 0 ? "下跌" : "上涨";
  const boundary =
    gap.boundary > 0 && gap.boundary < 0.0001
      ? "<0.0001"
      : formatNumber(gap.boundary, 4);
  return `还差${name} · ${direction}${amount}% · 边界 ${boundary}`;
}
export function filterFundamentals(
  rows: WatchDisplayRow[],
  active: Fundamental[],
) {
  let missing = 0;
  const matches = rows.filter((row) => {
    if (active.some((k) => row.screen?.[k] === false)) return false;
    if (active.some((k) => row.screen?.[k] == null)) {
      missing++;
      return false;
    }
    return true;
  });
  return { matches, missing };
}
export function candidates(
  rows: WatchDisplayRow[],
  favorites: Set<string>,
  filters: Fundamental[],
) {
  const eligible = rows.filter(
    (r) =>
      !favorites.has(canonical(r.company.symbol)) &&
      !r.company.symbol.endsWith(".BJ") &&
      !dataWarning(r) &&
      countMet(r) >= 2,
  );
  const { matches, missing } = filterFundamentals(eligible, filters);
  const top = matches
    .sort(
      (a, b) =>
        countMet(b) - countMet(a) ||
        cmpNum(
          Math.abs(a.screen?.gap?.changePct ?? NaN),
          Math.abs(b.screen?.gap?.changePct ?? NaN),
          1,
        ) ||
        cmpNum(a.latest?.yieldPct, b.latest?.yieldPct, -1) ||
        a.company.symbol.localeCompare(b.company.symbol),
    )
    .slice(0, 5);
  return { matches: top, missing };
}

export const metOptions = [
  ["all", "全部达标情况"],
  ["3", "满足 3 项"],
  ["2", "满足 2 项"],
  ["1", "满足 1 项"],
  ["0", "满足 0 项"],
  ["unknown", "数据待核实"],
] as const;
function matchesMet(row: WatchDisplayRow, met: string) {
  if (met === "all") return true;
  return dataWarning(row) ? met === "unknown" : String(countMet(row)) === met;
}
