import { Act, Badge, Menu, Money } from "../../components/ui";
import * as Fmt from "../../lib/format";
import type * as U from "../../types/user";
import { isClosedHolding, unrealizedProfit } from "./holdingMetrics";
const ISSUE_LABEL: Record<U.DataIssue["code"], string> = {
  missingFxRate: "补汇率",
  pendingCorporateAction: "确认拆合股",
  quarantinedTrades: "修复交易链",
  cashNeedsReconciliation: "核对存款",
  invalidTargetWeights: "编辑目标权重",
};
const REF_STATUS = new Set([
  "unconfirmed",
  "provisional",
  "corporate_pending_price",
]);
const pnlCls = (v: number | string | null | undefined) =>
  v == null || Number(v) === 0 ? "" : Number(v) > 0 ? "gain" : "loss";
export function AssetAmountRow(p: {
  holding: U.Holding;
  issues?: U.DataIssue[];
  onRepair?: (issue: U.DataIssue) => void;
  source?: string;
  observedOn?: string;
  realizedPnl?: number | string;
  onOpen?: () => void;
  onEdit: () => void;
  onDelete: () => void;
  onTrade?: () => void;
  confirmedOn?: string;
  disabled?: boolean;
  canDelete?: boolean;
  exact?: U.AccountingHolding;
  optionTotals?: U.StockOptionTotals;
}) {
  const {
    holding: h,
    disabled = false,
    canDelete = true,
    exact,
    optionTotals,
    issues = [],
  } = p;
  const inv = h.assetClass !== "现金",
    unusable = exact?.usable === false,
    closed =
      isClosedHolding(h, p.realizedPnl != null || Boolean(optionTotals)) &&
      !optionTotals?.openContracts,
    pnl = optionTotals
      ? optionTotals.unrealizedProfit
      : exact
        ? exact.unrealizedProfit
        : unrealizedProfit(h, p.realizedPnl != null),
    settled = exact ? exact.settledProfit : p.realizedPnl,
    money = (v: number | string) => Fmt.formatAmount(v, h.currency),
    qtyText =
      unusable || h.quantity == null
        ? "—"
        : Fmt.formatNumber(exact?.quantity ?? h.quantity, 4),
    priceTxt =
      unusable || h.currentPrice == null
        ? "—"
        : Fmt.formatNumber(exact?.currentPrice ?? h.currentPrice, 2, true),
    costTxt =
      unusable || h.costPrice == null
        ? "—"
        : Fmt.formatNumber(exact?.costPrice ?? h.costPrice, 2, true);
  return (
    <div
      className={`asset-list-row${inv ? "" : " cash-list-row"}${closed ? " closed-holding" : ""}`}
      role="row"
      onClick={(e) => {
        if (!disabled && !(e.target as HTMLElement).closest("button, .menu"))
          (p.onOpen ?? p.onEdit)();
      }}
    >
      <div role="cell" className="asset-identity">
        <Act
          c="text-button asset-name"
          d={disabled}
          on={p.onOpen ?? p.onEdit}
          label={"查看 " + h.name}
        >
          <strong>{h.name}</strong>
        </Act>
        {!inv && <small>{h.currency}</small>}
        {inv && (h.symbol || optionTotals || closed) && (
          <small>
            {h.symbol}
            {optionTotals ? `${h.symbol ? " · " : ""}含关联期权` : ""}
            {closed && <Badge>已清仓</Badge>}
          </small>
        )}
        {issues.map((issue) => (
          <div
            className="holding-data-issue"
            key={`${issue.code}-${issue.holdingIds.join()}`}
          >
            <Badge tone="warning">{issue.message}</Badge>
            <Act c="text-button" d={disabled} on={() => p.onRepair?.(issue)}>
              {ISSUE_LABEL[issue.code]}
            </Act>
          </div>
        ))}
      </div>
      {inv && (
        <>
          <div role="cell" data-label="数量" className="num">
            <span className="desktop-quantity">{qtyText}</span>
            <span className="mobile-quantity">
              数量 {qtyText} · 现价 <Money>{priceTxt}</Money>
            </span>
          </div>
          <div role="cell" data-label="现价 / 成本价" className="num">
            <Money
              title={`${p.observedOn || h.valuationDate || "日期未记录"} · ${p.source || "手工估值"}`}
            >
              {priceTxt}
            </Money>
            <small>
              成本 <Money>{costTxt}</Money>
            </small>
          </div>
        </>
      )}
      <div
        role="cell"
        data-label={inv ? "市值" : "余额"}
        className="asset-value"
      >
        <Money as="strong" className="num">
          {unusable ? "—" : money(exact?.marketValue ?? h.marketValue)}
        </Money>
        {inv && exact?.priceStatus && REF_STATUS.has(exact.priceStatus) && (
          <Badge title={`参考价 · ${h.valuationDate || "日期待补"}`}>
            参考价
          </Badge>
        )}
      </div>
      {!inv ? (
        <div role="cell" className="cash-confirmed-date" data-label="核对日期">
          {p.confirmedOn || h.valuationDate || "—"}
        </div>
      ) : (
        <>
          <div
            role="cell"
            data-label="浮动盈亏"
            className={unusable ? "" : pnlCls(pnl)}
          >
            <Money className="num">
              {unusable || pnl == null ? "—" : Fmt.formatSigned(pnl, money)}
            </Money>
            <small>
              {unusable ? null : !optionTotals &&
                pnl != null &&
                h.costBasis > 0 ? (
                <span className="pnl-percent num">
                  {Fmt.formatPercent((Number(pnl) / h.costBasis) * 100)}
                </span>
              ) : optionTotals ? (
                "股票与期权合计"
              ) : closed ? (
                "已清仓"
              ) : (
                "成本待补"
              )}
            </small>
          </div>
          <div
            role="cell"
            data-label="已结算收益"
            className={`num ${unusable ? "" : pnlCls(settled)}`}
          >
            <Money>
              {unusable || settled == null
                ? "—"
                : Fmt.formatSigned(settled, money)}
            </Money>
          </div>
        </>
      )}
      <div role="cell" className="row-actions">
        <Menu
          label={h.name + "更多操作"}
          disabled={disabled}
          items={[
            { label: "编辑 " + h.name, action: p.onEdit },
            ...(p.onTrade ? [{ label: "记录交易", action: p.onTrade }] : []),
            ...(canDelete
              ? [{ label: "删除 " + h.name, action: p.onDelete, danger: true }]
              : []),
          ]}
        />
      </div>
    </div>
  );
}
