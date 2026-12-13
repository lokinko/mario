import * as Icons from "lucide-react";
import { memo } from "react";
import type { WatchRow, WatchRules } from "../../api/watch";
import { Act, Badge } from "../../components/ui";
import { formatAmount } from "../../lib/format";
import * as Pres from "./presentation";
type RuleKey = "yield" | "daily" | "weekly";
const marker = (r: RuleKey) => (
  <span className="watch-rule-marker" aria-hidden="true">
    {{ yield: "①", daily: "②", weekly: "③" }[r]}
  </span>
);
export const WatchList = memo(function WatchList(p: {
  rows: Pres.WatchDisplayRow[];
  supplement: boolean;
  held: Set<string>;
  busy: boolean;
  rules: WatchRules;
  sort: Pres.WatchSort;
  onSort: (sort: Pres.WatchSort) => void;
  onPin: (row: WatchRow) => void;
  onDetails: (row: Pres.WatchDisplayRow) => void;
  onRead: (row: WatchRow) => void;
  onRetry: () => void;
  favorites: Set<string>;
  canAdd: boolean;
  onAdd: (row: Pres.WatchDisplayRow) => void;
}) {
  const minYield = p.rules.minYieldBps / 100;
  const sortTh = (
    label: string,
    first: Pres.WatchSort,
    second: Pres.WatchSort,
    firstDir: "ascending" | "descending",
    rule?: RuleKey,
    abs = false,
  ) => {
    if (p.supplement)
      return (
        <th scope="col" className={rule && `rule-${rule}`}>
          {rule && marker(rule)}
          {label}
        </th>
      );
    const dir =
      p.sort === first
        ? firstDir
        : p.sort === second
          ? firstDir === "ascending"
            ? "descending"
            : "ascending"
          : undefined;
    const Icon =
      dir === "ascending"
        ? Icons.ArrowUp
        : dir === "descending"
          ? Icons.ArrowDown
          : Icons.ArrowUpDown;
    const next = p.sort === first ? second : first;
    return (
      <th
        scope="col"
        className={rule && `rule-${rule}`}
        aria-sort={dir && abs ? "other" : dir}
      >
        <Act
          c="watch-sort-header"
          on={() => p.onSort(next)}
          label={`${label}：${dir ? `当前${Pres.sortOptions[p.sort]}，` : ""}点击按${Pres.sortOptions[next]}`}
          title={Pres.sortOptions[next]}
        >
          {rule && marker(rule)}
          {label}
          <Icon size={13} aria-hidden="true" />
        </Act>
      </th>
    );
  };
  return (
    <div className="panel watch-overview table-scroll">
      <table aria-label={p.supplement ? "补充候选对比" : "观察公司对比"}>
        <thead>
          <tr>
            <th>公司 / 行情日</th>
            {sortTh("收盘价", "price-asc", "price-desc", "ascending")}
            {sortTh("TTM 股息率", "yield", "yield-asc", "descending", "yield")}
            <th scope="col" className="rule-yield">
              {marker("yield")}
              {minYield}% 参考价
            </th>
            {sortTh(
              `距日线${Pres.referenceLabels[p.rules.daily.reference]}`,
              "daily",
              "daily-far",
              "ascending",
              "daily",
              true,
            )}
            {sortTh(
              `距周线${Pres.referenceLabels[p.rules.weekly.reference]}`,
              "weekly",
              "weekly-far",
              "ascending",
              "weekly",
              true,
            )}
            <th>{p.supplement ? "达标与差距" : "达标与变化"}</th>
          </tr>
        </thead>
        <tbody>
          {p.rows.map((row) => {
            const refPrice = row.dividendPrices.find(
              (x) => x.yieldPct === minYield,
            )?.price;
            const warning = row.company.symbol.endsWith(".BJ")
              ? "仅收录目录"
              : Pres.dataWarning(row);
            const met = Pres.countMet(row);
            const change = row.watch && Pres.changeLabel(row.watch);
            const gap = Pres.gapLabel(row);
            const pinned = row.watch?.entry.pinned,
              saved = p.favorites.has(Pres.canonical(row.company.symbol)),
              PinIcon = pinned ? Icons.PinOff : Icons.Pin;
            return (
              <tr
                key={row.company.symbol}
                className={row.watch?.alert ? "watch-unread" : ""}
              >
                <td data-label="公司">
                  <div className="watch-company-line">
                    <Act c="watch-company" on={() => p.onDetails(row)}>
                      <strong>{row.company.name}</strong>
                      <small>
                        {row.company.symbol} ·{" "}
                        {p.held.has(Pres.canonical(row.company.symbol))
                          ? "已持有"
                          : "未持有"}{" "}
                        <span>· {row.latest?.observedOn ?? "尚无行情"}</span>
                      </small>
                    </Act>
                    {row.watch && (
                      <Act
                        c={`watch-pin-toggle ${pinned ? "pinned" : ""}`}
                        d={p.busy}
                        on={() => p.onPin(row.watch!)}
                        label={`${pinned ? "取消置顶" : "置顶"}${row.company.name}`}
                        title={pinned ? "取消置顶" : "置顶"}
                      >
                        <PinIcon size={14} aria-hidden="true" />
                      </Act>
                    )}
                  </div>
                </td>
                <td data-label="收盘价" className="watch-numeric">
                  {Pres.number(row.latest?.price)}
                </td>
                <td
                  data-label="TTM 股息率"
                  className={`watch-numeric rule-yield ${Pres.checks(row)[0] === true ? "watch-met" : ""}`}
                >
                  <span className="watch-value">
                    {row.latest?.yieldMatchesRule && (
                      <span aria-label="已达标">✓ </span>
                    )}
                    {Pres.number(row.latest?.yieldPct, "%")}
                  </span>
                </td>
                <td
                  data-label={`${minYield}% 参考价`}
                  className="watch-numeric rule-yield"
                >
                  {refPrice != null ? formatAmount(refPrice) : "—"}
                </td>
                {(["daily", "weekly"] as const).map((k) => (
                  <td
                    key={k}
                    data-label={`距${k === "daily" ? "日" : "周"}线${Pres.referenceLabels[p.rules[k].reference]}`}
                    className={`watch-numeric rule-${k} ${row.latest?.[k]?.matchesRule ? "watch-met" : ""}`}
                  >
                    <span className="watch-value">
                      {row.latest?.[k]?.matchesRule && (
                        <span aria-label="已达标">✓ </span>
                      )}
                      {Pres.distance(row.latest?.[k]?.distancePct)}
                    </span>
                  </td>
                ))}
                <td data-label="状态">
                  <div className="watch-row-status">
                    <Badge tone={!warning && met === 3 ? "success" : "neutral"}>
                      {warning
                        ? row.latest
                          ? "待核实"
                          : warning
                        : `${met} / 3 达标`}
                    </Badge>
                    {row.watch?.alert && (
                      <Act
                        c="watch-alert-button"
                        d={p.busy}
                        on={() => p.onRead(row.watch!)}
                      >
                        <Icons.Bell size={13} />
                        标为已读
                      </Act>
                    )}
                    {!row.watch && !row.company.symbol.endsWith(".BJ") && (
                      <Act
                        c={`watch-favorite-toggle ${saved ? "saved" : ""}`}
                        d={p.busy || saved || !p.canAdd}
                        label={`${saved ? "已在自选" : "加入自选"}${row.company.name}`}
                        title={saved ? "已在自选" : "加入自选"}
                        on={() => p.onAdd(row)}
                      >
                        <Icons.Star
                          size={16}
                          fill={saved ? "currentColor" : "none"}
                          aria-hidden="true"
                        />
                      </Act>
                    )}
                  </div>
                  {warning && row.latest && (
                    <div className="watch-data-issue">{warning}</div>
                  )}
                  {change && (
                    <div className="watch-change">
                      {!warning && row.watch?.previousClose && (
                        <span>较 {row.watch.previousClose.day} </span>
                      )}
                      <strong>{change}</strong>
                    </div>
                  )}
                  {gap && <div className="watch-gap">{gap}</div>}
                  {row.watch && warning && (
                    <Act c="text-button watch-retry" d={p.busy} on={p.onRetry}>
                      重新检查数据
                    </Act>
                  )}
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
});
