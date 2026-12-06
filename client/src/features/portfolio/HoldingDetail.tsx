import { useEffect, useState } from "react";
import { Act, Menu, Money } from "../../components/ui";
import { formatMoney, formatSigned } from "../../lib/format";
import type { Holding, Snapshot } from "../../types/user";
import { HoldingTrades } from "./HoldingTrades";
import { StockOptions } from "./StockOptions";
import { isClosedHolding } from "./holdingMetrics";
export function HoldingDetail(p: {
  snapshot: Snapshot;
  holding: Holding;
  busy: boolean;
  editingTrade: boolean;
  onEditingTradeChange: (editing: boolean) => void;
  onEdit: () => void;
  onDelete: () => void;
  onUpdate: (snapshot: Snapshot) => void;
  flash: (message: string) => void;
}) {
  const { snapshot, holding: h, busy, editingTrade } = p;
  const [stockEdit, setStockEdit] = useState(false),
    [optEdit, setOptEdit] = useState(false),
    [declaringSplit, setDeclaringSplit] = useState(false),
    [addingOption, setAddingOption] = useState(false);
  useEffect(() => {
    p.onEditingTradeChange(stockEdit || optEdit);
    return () => p.onEditingTradeChange(false);
  }, [stockEdit, optEdit, p.onEditingTradeChange]);
  const summary = snapshot.holdingTradeSummaries?.[h.id],
    usable = snapshot.accounting?.holdings[h.id]?.usable !== false,
    trades = (snapshot.holdingTrades ?? []).filter((t) => t.holdingId === h.id),
    canSplit =
      !snapshot.optionContracts?.[h.id] &&
      trades.length > 0 &&
      !snapshot.clearedTradeHoldings?.includes(h.id),
    hasOpts = Object.values(snapshot.optionContracts ?? {}).some(
      (c) => c.underlyingId === h.id,
    );
  const stats: [string, string][] = [
    [
      "当前市值",
      !usable
        ? "—"
        : formatMoney(h.exactValues?.marketValue ?? h.marketValue, h.currency),
    ],
    [
      "持仓总成本",
      usable && (h.costBasis > 0 || isClosedHolding(h, Boolean(summary)))
        ? formatMoney(h.exactValues?.costBasis ?? h.costBasis, h.currency)
        : "—",
    ],
    [
      "已结算盈亏",
      !usable
        ? "—"
        : summary
          ? formatSigned(summary.settledProfit, (v) =>
              formatMoney(v, h.currency),
            )
          : "未录入交易",
    ],
  ];
  return (
    <>
      <dl className="detail-grid holding-detail-summary">
        {stats.map(([k, v]) => (
          <div key={k}>
            <dt>{k}</dt>
            <dd>
              <Money className="num">{v}</Money>
            </dd>
          </div>
        ))}
      </dl>
      {h.assetClass === "股票" && (
        <StockOptions
          key={h.id}
          snapshot={snapshot}
          stock={h}
          disabled={busy || stockEdit}
          openAdd={addingOption}
          onAddClosed={() => setAddingOption(false)}
          onEditingChange={setOptEdit}
          onUpdate={p.onUpdate}
          flash={p.flash}
        />
      )}
      {h.assetClass !== "现金" && (
        <>
          <h3>交易明细</h3>
          <fieldset
            disabled={busy || optEdit}
            className="holding-trades-controls"
          >
            <HoldingTrades
              key={h.id}
              snapshot={snapshot}
              holding={h}
              hideSummary
              declaringSplit={declaringSplit}
              onDeclareSplitDone={() => setDeclaringSplit(false)}
              onEditingChange={setStockEdit}
              onUpdate={p.onUpdate}
              flash={p.flash}
            />
          </fieldset>
        </>
      )}
      <div className="detail-actions holding-detail-footer">
        <Act
          c="primary"
          d={busy || editingTrade}
          title={editingTrade ? "请先保存或取消当前交易" : undefined}
          on={p.onEdit}
        >
          编辑资产
        </Act>
        <Menu
          label="更多持仓操作"
          disabled={busy || editingTrade}
          items={[
            ...(canSplit
              ? [{ label: "登记拆合股", action: () => setDeclaringSplit(true) }]
              : []),
            ...(h.assetClass === "股票" && !hasOpts
              ? [{ label: "添加期权合约", action: () => setAddingOption(true) }]
              : []),
            { label: "删除持仓", action: p.onDelete, danger: true },
          ]}
        />
      </div>
    </>
  );
}
