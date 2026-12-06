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
      <table aria-label="观察公司对比">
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
            <th>观察状态</th>
          </tr>
        </thead>
        <tbody>
          {p.rows.map((row) => {
            const refPrice = row.dividendPrices.find(
              (x) => x.yieldPct === minYield,
            )?.price;
            const pinned = row.watch?.entry.pinned,
              saved = p.favorites.has(row.company.symbol),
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
<<<<<<< HEAD
                        {p.held.has(row.company.symbol) ? "已持有" : "未持有"}
=======
                        {held.has(row.company.symbol) ? "已持有" : "未持有"} ·{" "}
                        {row.latest?.observedOn ?? "尚无行情"}
>>>>>>> main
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
                      {Pres.distance(row.latest?.[k]?.distancePct)}
                    </span>
                  </td>
                ))}
                <td data-label="状态">
                  <div className="watch-row-status">
                    <Badge
                      tone={
                        row.latest?.status === "attention"
                          ? "success"
                          : "neutral"
                      }
                    >
                      {row.latest
                        ? Pres.statuses[row.latest.status]
                        : "等待首次检查"}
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
                  {(row.refreshFailed ||
                    Boolean(row.latest?.issues.length)) && (
                    <div className="watch-data-issue">
                      <span>
                        {row.refreshFailed
                          ? "本次来源读取失败，保留上次结果与日期。"
                          : row.latest?.issues
                              .map((i) => Pres.issueLabels[i])
                              .join("；")}
                      </span>
                      {row.watch && (
                        <Act c="text-button" d={p.busy} on={p.onRetry}>
                          重新检查数据
                        </Act>
                      )}
                    </div>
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
