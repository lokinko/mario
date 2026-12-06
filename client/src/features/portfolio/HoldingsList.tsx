import { Search } from "lucide-react";
<<<<<<< HEAD
import { useCallback, useMemo, type ReactNode } from "react";
import { Act, Button, EmptyState, Input, Sel, Tag } from "../../components/ui";
import type { Holding, Snapshot } from "../../types/user";
import { isClosedHolding } from "./holdingMetrics";
=======
import {
  useCallback,
  useEffect,
  useMemo,
  useState,
  type ReactNode,
} from "react";
import type { Holding, Snapshot } from "../../types/user";
import { isClosedHolding } from "./holdingMetrics";

function useIsCompactViewport() {
  const [compact, setCompact] = useState(() =>
    typeof window !== "undefined" && typeof window.matchMedia === "function"
      ? window.matchMedia("(max-width: 600px)").matches
      : false,
  );
  useEffect(() => {
    if (
      typeof window === "undefined" ||
      typeof window.matchMedia !== "function"
    )
      return;
    const media = window.matchMedia("(max-width: 600px)");
    const update = () => setCompact(media.matches);
    update();
    media.addEventListener?.("change", update);
    return () => media.removeEventListener?.("change", update);
  }, []);
  return compact;
}

>>>>>>> main
export type HoldingSort =
  "value-desc" | "value-asc" | "pnl-desc" | "pnl-asc" | "name";
export type HoldingFilters = {
  search: string;
  sort: HoldingSort;
  showClosed: boolean;
};
export const defaultHoldingFilters: HoldingFilters = {
  search: "",
  sort: "value-desc",
  showClosed: false,
};
const COLS: [string, "name" | "value" | "pnl" | null][] = [
  ["资产 / 币种", "name"],
  ["持仓数", null],
  ["现价 / 成本价", null],
  ["当前市值", "value"],
  ["浮动盈亏", "pnl"],
  ["已结算收益", null],
  ["操作", null],
];
const SORT_OPTS: [HoldingSort, string][] = [
  ["value-desc", "市值从高到低"],
  ["value-asc", "市值从低到高"],
  ["pnl-desc", "浮动盈亏从高到低"],
  ["pnl-asc", "浮动盈亏从低到高"],
  ["name", "名称排序"],
];
export function HoldingsList(p: {
  snapshot: Snapshot;
  holdings: Holding[];
  filters: HoldingFilters;
  onFiltersChange: (filters: HoldingFilters) => void;
  renderRow: (holding: Holding) => ReactNode;
  onRecordTrade: () => void;
}) {
<<<<<<< HEAD
  const { search, sort, showClosed } = p.filters;
  const upd = (u: Partial<HoldingFilters>) =>
    p.onFiltersChange({ ...p.filters, ...u });
  const ccy = p.snapshot.profile.baseCurrency;
=======
  const compactViewport = useIsCompactViewport();
  const { search, sort, showClosed } = filters;
  const update = (changes: Partial<HoldingFilters>) =>
    onFiltersChange({ ...filters, ...changes });
  const currency = snapshot.profile.baseCurrency;
>>>>>>> main
  const closed = useCallback(
    (item: Holding) =>
      isClosedHolding(
        item,
        Boolean(
          p.snapshot.holdingTradeSummaries?.[item.id] ||
          p.snapshot.stockOptionTotals?.[item.id],
        ),
      ) && !p.snapshot.stockOptionTotals?.[item.id]?.openContracts,
    [p.snapshot.holdingTradeSummaries, p.snapshot.stockOptionTotals],
  );
  const closedCount = useMemo(
    () => p.holdings.filter(closed).length,
    [p.holdings, closed],
  );
  const query = search.trim().toLocaleLowerCase();
  const visible = useMemo(
    () =>
      p.holdings.filter(
        (h) =>
          (showClosed || !closed(h)) &&
          `${h.name} ${h.symbol} ${h.assetClass} ${h.currency}`
            .toLocaleLowerCase()
            .includes(query),
      ),
    [p.holdings, showClosed, closed, query],
  );
  const groups = useMemo(
    () =>
      [...new Set(visible.map((h) => h.currency))]
        .sort((a, b) => (a === ccy ? -1 : b === ccy ? 1 : a.localeCompare(b)))
        .map((code) => ({
          currency: code,
          holdings: visible.filter((h) => h.currency === code),
        })),
    [visible, ccy],
  );
  const hasMissingFx = useMemo(
    () =>
      p.holdings.some(
        (h) =>
          !closed(h) &&
          h.currency !== ccy &&
          !(h.fxRateToBase != null && h.fxRateToBase > 0),
      ),
    [p.holdings, closed, ccy],
  );
  if (!p.holdings.length)
    return (
      <div
        className="facts-assets investment-assets"
        role="table"
        aria-label="持仓列表"
        aria-colcount={7}
      >
        <div role="row">
          <div role="cell" aria-colspan={7}>
            <EmptyState
              title="还没有持仓"
              action={
                <Button type="primary" onClick={p.onRecordTrade}>
                  记录第一笔交易
                </Button>
              }
            />
          </div>
        </div>
      </div>
    );
  const colDir = (k: "name" | "value" | "pnl" | null) =>
    !k
      ? undefined
      : k === "name"
        ? sort === "name"
          ? "ascending"
          : undefined
        : sort.startsWith(k)
          ? sort.endsWith("asc")
            ? "ascending"
            : "descending"
          : undefined;
  return (
    <>
      <p className="sr-only" id="holdings-sort-help">
        {sort === "name"
          ? "按币种分组，组内按名称排列 · 已清仓默认收起"
          : sort.startsWith("pnl")
            ? `按币种分组，组内按原币浮动盈亏${sort === "pnl-asc" ? "从低到高" : "从高到低"}排列 · 已清仓默认收起`
            : `按币种分组，组内按折合 ${ccy} 市值${sort === "value-asc" ? "从低到高" : "从高到低"}排列 · 已清仓默认收起，展开后按最近交易排列`}
        {sort !== "name" &&
          hasMissingFx &&
          " · 缺少汇率的资产排在未清仓资产末尾"}
      </p>
      <div className="holdings-toolbar" data-presentation="true">
        <div className="position-filters">
          <Tag variant="filled">{visible.length} 项</Tag>
          {closedCount > 0 && (
            <button
              className="text-button closed-toggle"
              data-presentation="true"
              aria-expanded={showClosed}
              onClick={() => update({ showClosed: !showClosed })}
            >
              {showClosed ? "收起已清仓" : "已清仓"} {closedCount} 项 ›
            </button>
          )}
        </div>
        <div className="holdings-tools">
          <div className="holdings-search">
            <Input
              prefix={<Search size={15} aria-hidden="true" />}
              type="search"
              aria-label="搜索持仓"
              placeholder="搜索名称、代码或币种"
              value={search}
              onChange={(e) => upd({ search: e.target.value })}
            />
          </div>
<<<<<<< HEAD
          <Sel
            label="持仓排序"
            describedBy="holdings-sort-help"
            v={sort}
            on={(v) => upd({ sort: v as HoldingSort })}
            opts={SORT_OPTS}
          />
=======
          {compactViewport && (
            <select
              aria-label="持仓排序"
              aria-describedby="holdings-sort-help"
              value={sort}
              onChange={(event) =>
                update({ sort: event.target.value as HoldingSort })
              }
            >
              <option value="value-desc">市值从高到低</option>
              <option value="value-asc">市值从低到高</option>
              <option value="pnl-desc">浮动盈亏从高到低</option>
              <option value="pnl-asc">浮动盈亏从低到高</option>
              <option value="name">名称排序</option>
            </select>
          )}
>>>>>>> main
        </div>
      </div>
      <div
        className="facts-assets investment-assets"
        role="table"
        aria-label="持仓列表"
        aria-colcount={7}
      >
        <div role="row" className="holdings-list-header">
          {COLS.map(([label, key]) => {
            const dir = colDir(key);
            return (
              <span role="columnheader" key={label} aria-sort={dir}>
                {key ? (
                  <Act
                    c="column-sort"
                    data-presentation="true"
                    on={() =>
                      upd({
                        sort:
                          key === "name"
                            ? "name"
                            : sort === `${key}-desc`
                              ? `${key}-asc`
                              : `${key}-desc`,
                      })
                    }
                  >
                    {label}
                    {dir === "ascending"
                      ? " ▲"
                      : dir === "descending"
                        ? " ▼"
                        : ""}
                  </Act>
                ) : (
                  label
                )}
              </span>
            );
          })}
        </div>
        {groups.map((g) => (
          <div
            role="rowgroup"
            aria-label={g.currency + " 持仓"}
            key={g.currency}
          >
<<<<<<< HEAD
            <div role="row" className="holdings-currency-header">
              <div role="cell" aria-colspan={7}>
                <strong>{g.currency}</strong>
                <span>{g.holdings.length} 项持仓</span>
              </div>
            </div>
            {g.holdings.map(p.renderRow)}
=======
            {groups.length > 1 && (
              <div role="row" className="holdings-currency-header">
                <div role="cell" aria-colspan={7}>
                  <strong>{group.currency}</strong>
                  <span>{group.holdings.length} 项持仓</span>
                </div>
              </div>
            )}
            {group.holdings.map(renderRow)}
>>>>>>> main
          </div>
        ))}
        {!visible.length && (
          <div className="empty-state" role="row">
            <div role="cell" aria-colspan={7}>
              <p>{query ? "没有找到匹配的持仓。" : "暂无未清仓持仓。"}</p>
              {query && (
                <Act c="text-button" on={() => upd({ search: "" })}>
                  清除筛选
                </Act>
              )}
            </div>
          </div>
        )}
      </div>
<<<<<<< HEAD
      {closedCount > 0 && (
        <Act
          c="text-button closed-toggle"
          data-presentation="true"
          aria-expanded={showClosed}
          on={() => upd({ showClosed: !showClosed })}
        >
          {showClosed ? "收起已清仓" : "已清仓"} {closedCount} 项 ›
        </Act>
      )}
=======
>>>>>>> main
    </>
  );
}
