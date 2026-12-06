import {
  Act,
  Button,
  Callout,
  Input,
  Money,
  Sel,
  useDrawerControls,
} from "../../components/ui";
import { isPendingFinancialRequest } from "../../api/portfolio/financialRequest";
import { FinancialHistory } from "./FinancialHistory";
import { useEffect, useRef, useState } from "react";
import { Plus, X } from "lucide-react";
import * as PortfolioApi from "../../api/portfolio";
import type * as UserTypes from "../../types/user";
import { formatMoney, formatNumber, formatSigned } from "../../lib/format";
import { localDateValue } from "../../lib/dates";
const TRADE_NAMES: Record<UserTypes.HoldingTradeKind, string> = {
  buy: "买入",
  sell: "卖出",
  dividend: "现金分红",
  expire: "到期作废",
};
const PAGE_SIZE = 5,
  validNumber = (s: string) =>
    /^(?:0|[1-9]\d*)(?:\.\d{1,8})?$/.test(s) && Number(s) <= 1e15;
function estimate(qty: string, price: string, currency: string, mult = "1") {
  if (!validNumber(qty) || !validNumber(price)) return "";
  const digits =
    new Intl.NumberFormat("zh-CN", {
      style: "currency",
      currency,
    }).resolvedOptions().maximumFractionDigits ?? 2;
  const scaled = (s: string) => {
    const [w, f = ""] = s.split(".");
    return BigInt(w) * 100000000n + BigInt(f.padEnd(8, "0"));
  };
  const div = 10n ** BigInt(16 - digits),
    s = ((scaled(qty) * scaled(price) * BigInt(Number(mult)) + div / 2n) / div)
      .toString()
      .padStart(digits + 1, "0");
  return digits ? s.slice(0, -digits) + "." + s.slice(-digits) : s;
}
type Draft = Omit<UserTypes.HoldingTradeFields, "sequence"> & {
  sequence: string;
};
const emptyDraft = (account = ""): Draft => ({
  kind: "buy",
  occurredOn: localDateValue(new Date()),
  sequence: "1",
  quantity: "",
  price: "",
  grossAmount: "",
  fees: "0",
  taxes: "0",
  account,
  externalId: "",
  note: "",
});
export function HoldingTrades({
  snapshot,
  holding,
  newOption,
  onUpdate,
  onClose,
  onEditingChange,
  flash,
  hideSummary = false,
  declaringSplit = false,
  onDeclareSplitDone,
}: {
  snapshot: UserTypes.Snapshot;
  holding?: UserTypes.Holding;
  newOption?: {
    contract: UserTypes.OptionContract;
    name: string;
    currency: string;
  };
  onUpdate: (snapshot: UserTypes.Snapshot) => void;
  onClose?: () => void;
  onEditingChange?: (editing: boolean) => void;
  flash: (message: string) => void;
  hideSummary?: boolean;
  declaringSplit?: boolean;
  onDeclareSplitDone?: () => void;
}) {
  const option = holding
    ? snapshot.optionContracts?.[holding.id]
    : newOption?.contract;
  const names = option
    ? {
        buy: option.side === "long" ? "买入开仓" : "买入平仓",
        sell: option.side === "long" ? "卖出平仓" : "卖出开仓",
        dividend: "现金分红",
        expire: "到期作废",
      }
    : TRADE_NAMES;
  const trades = (snapshot.holdingTrades ?? []).filter(
      (t) => t.holdingId === holding?.id,
    ),
    ordered = [...trades].sort(
      (a, b) =>
        b.occurredOn.localeCompare(a.occurredOn) || b.sequence - a.sequence,
    ),
    [page, setPage] = useState(1),
    pageCount = Math.max(1, Math.ceil(ordered.length / PAGE_SIZE)),
    currentPage = Math.min(page, pageCount),
    visibleTrades = ordered.slice(
      (currentPage - 1) * PAGE_SIZE,
      currentPage * PAGE_SIZE,
    ),
    summary = holding
      ? snapshot.holdingTradeSummaries?.[holding.id]
      : undefined,
    [uncertain, setUncertain] = useState(false),
    [open, setOpen] = useState(!holding),
    [editing, setEditing] = useState<UserTypes.HoldingTrade | null>(null),
    [draft, setDraft] = useState<Draft>(() => ({
      ...emptyDraft(option?.account ?? summary?.account),
      kind: newOption?.contract.side === "short" ? "sell" : "buy",
    })),
    [meta, setMeta] = useState({
      name: "",
      symbol: "",
      assetClass: "股票" as UserTypes.Holding["assetClass"],
      currency:
        holding?.currency ??
        newOption?.currency ??
        (["CNY", "HKD", "USD"].includes(snapshot.profile.baseCurrency)
          ? snapshot.profile.baseCurrency
          : "CNY"),
    }),
    currency = holding?.currency ?? newOption?.currency ?? meta.currency,
    quarantined = Boolean(
      holding && snapshot.clearedTradeHoldings?.includes(holding.id),
    ),
    [busy, setBusy] = useState(false),
    [error, setError] = useState(""),
    pendingAction = useRef<(() => Promise<UserTypes.Snapshot>) | null>(null),
    pendingDelete = useRef(false),
    pending = useRef(false),
    attempt = useRef<{ key: string; id: string } | null>(null),
    revision = useRef(
      holding ? (snapshot.holdingRevisions?.[holding.id] ?? null) : null,
    ),
    drawer = useDrawerControls();
  useEffect(
    () => (
      onEditingChange?.(open || uncertain || busy),
      () => onEditingChange?.(false)
    ),
    [open, uncertain, busy, onEditingChange],
  );
  useEffect(
    () => (drawer.setBusy(busy || uncertain), () => drawer.setBusy(false)),
    [busy, uncertain, drawer],
  );
  const money = (v: string | number) => formatMoney(v, currency, 2),
    isDividend = draft.kind === "dividend",
    isExpiry = draft.kind === "expire",
    gross = isExpiry
      ? "0"
      : draft.grossAmount ||
        estimate(
          draft.quantity,
          draft.price,
          currency,
          option?.multiplier ?? "1",
        ),
    expense = Number(draft.fees) + Number(draft.taxes),
    cash =
      draft.kind === "buy"
        ? -(Number(gross) + expense)
        : Number(gross) - expense,
    today = localDateValue(new Date());
  const valid = Boolean(
    (holding || newOption || meta.name.trim()) &&
    draft.account.trim() &&
    draft.occurredOn &&
    draft.occurredOn <= today &&
    /^[1-9]\d{0,6}$/.test(draft.sequence) &&
    Number(draft.sequence) <= 1e6 &&
    validNumber(gross) &&
    (isExpiry || Number(gross) > 0) &&
    validNumber(draft.fees) &&
    validNumber(draft.taxes) &&
    (isDividend ||
      (validNumber(draft.quantity) &&
        Number(draft.quantity) > 0 &&
        validNumber(draft.price) &&
        (isExpiry || Number(draft.price) > 0))) &&
    (!option ||
      (Number.isInteger(Number(draft.quantity)) &&
        draft.occurredOn <= option.expiresOn)) &&
    Number(gross) + expense <= 1e15,
  );
  const nextSeq = (date: string) =>
    String(
      Math.max(
        0,
        ...trades.filter((t) => t.occurredOn === date).map((t) => t.sequence),
      ) + 1,
    );
  const expirePatch = () => ({
    occurredOn: option!.expiresOn,
    quantity: summary?.quantity ?? "",
    price: "0",
    grossAmount: "0",
    sequence: nextSeq(option!.expiresOn),
  });
  const begin = (
    kind: UserTypes.HoldingTradeKind,
    t?: UserTypes.HoldingTrade,
  ) => {
    revision.current = holding
      ? (snapshot.holdingRevisions?.[holding.id] ?? null)
      : null;
    setEditing(t ?? null);
    setDraft(
      t
        ? { ...t, sequence: String(t.sequence) }
        : {
            ...emptyDraft(summary?.account),
            kind,
            sequence: nextSeq(today),
            ...(kind === "expire" ? expirePatch() : {}),
          },
    );
    attempt.current = null;
    setError("");
    setOpen(true);
  };
  const close = () => (
    setOpen(false),
    setEditing(null),
    setError(""),
    onClose?.()
  );
  const exec = async (
    fn: () => Promise<UserTypes.Snapshot>,
    onOk: (s: UserTypes.Snapshot) => void,
  ) => {
    pending.current = true;
    setBusy(true);
    setError("");
    try {
      onOk(await fn());
    } catch (e) {
      setUncertain(isPendingFinancialRequest(e));
      setError(String(e));
    } finally {
      pending.current = false;
      setBusy(false);
    }
  };
  async function save() {
    if (!valid || pending.current || uncertain) return;
    const fields: UserTypes.HoldingTradeFields = {
      kind: draft.kind,
      occurredOn: draft.occurredOn,
      sequence: Number(draft.sequence),
      quantity: isDividend ? "0" : draft.quantity,
      price: isDividend || isExpiry ? "0" : draft.price,
      grossAmount: gross,
      fees: draft.fees,
      taxes: draft.taxes,
      account: draft.account.trim(),
      externalId: draft.externalId.trim(),
      note: draft.note.trim(),
    };
    const input = {
      ...fields,
      holdingId: holding?.id ?? "",
      expectedRevision: revision.current,
      newHolding: holding
        ? null
        : newOption
          ? {
              name: newOption.name,
              symbol: "",
              assetClass: "期权" as const,
              currency,
              option: newOption.contract,
            }
          : {
              name: meta.name.trim(),
              symbol: meta.symbol.trim(),
              assetClass: meta.assetClass,
              currency,
            },
    };
    const key = JSON.stringify(input);
    if (attempt.current?.key !== key)
      attempt.current = { key, id: crypto.randomUUID() };
    pendingDelete.current = false;
    pendingAction.current = editing
      ? () =>
          PortfolioApi.updateHoldingTrade(editing.id, {
            ...fields,
            expectedRevision: revision.current ?? "",
          })
      : () =>
          PortfolioApi.saveHoldingTrade({
            ...input,
            requestId: attempt.current!.id,
          });
    await exec(pendingAction.current, (next) => {
      drawer.markClean();
      onUpdate(next);
      setPage(1);
      attempt.current = null;
      setDraft(emptyDraft(fields.account));
      close();
      flash(
        editing
          ? "交易已修改，持仓和收益已重新计算"
          : "真实交易已保存，持仓和收益已更新",
      );
    });
  }
  async function remove(t: UserTypes.HoldingTrade) {
    if (pending.current || open || uncertain) return;
    const expectedRevision = snapshot.holdingRevisions?.[t.holdingId];
    if (
      !window.confirm(
        `确认删除“${holding?.name}”在 ${t.occurredOn} 的第 ${t.sequence} 笔${names[t.kind]}？\n账户：${t.account} · 金额：${money(t.grossAmount)}\n删除后重算持仓和盈亏，不影响存款余额；更正历史保留。`,
      )
    )
      return;
    pendingDelete.current = true;
    pendingAction.current = () =>
      expectedRevision
        ? PortfolioApi.deleteHoldingTrade(t.id, { expectedRevision })
        : Promise.reject(new Error("持仓版本缺失，请刷新后重试"));
    await exec(
      pendingAction.current,
      (next) => (onUpdate(next), flash("交易已删除，持仓和盈亏已更新")),
    );
  }
  async function recheck() {
    if (busy || !pendingAction.current) return;
    await exec(pendingAction.current, (next) => {
      onUpdate(next);
      setUncertain(false);
      if (!pendingDelete.current)
        (drawer.markClean(),
          setDraft(emptyDraft(draft.account)),
          (attempt.current = null),
          close());
      flash("操作结果已确认，未重新创建交易");
    });
  }
  const field = (
    key: keyof Draft,
    label: string,
    o: { type?: string; maxLength?: number; required?: boolean } = {},
  ) => (
    <label>
      <span>{label}</span>
      <Input
        type={o.type ?? "text"}
        inputMode={
          ["quantity", "price", "grossAmount", "fees", "taxes"].includes(key)
            ? "decimal"
            : undefined
        }
        value={draft[key]}
        maxLength={o.maxLength ?? 32}
        required={o.required}
        max={key === "occurredOn" ? today : undefined}
        onChange={(e) =>
          setDraft((d) => ({
            ...d,
            [key]: e.target.value,
            ...(key === "occurredOn" && !editing
              ? { sequence: nextSeq(e.target.value) }
              : {}),
          }))
        }
      />
    </label>
  );
  const actOff = busy || uncertain || open,
    grossLabel = isDividend
      ? `税前现金分红（${currency}）`
      : `成交金额（${currency}）`;
  return (
    <div className="holding-trades">
      {quarantined && <p>请在下方预览并修复原始记录；修复前不能新增交易。</p>}
      {holding && (
        <div className="trade-toolbar holding-trade-actions">
          {(option
            ? (["buy", "sell", "expire"] as const)
            : (["buy", "sell", "dividend"] as const)
          ).map((k) => (
            <Act
              key={k}
              c="secondary"
              d={
                actOff ||
                quarantined ||
                (k === "expire" && option!.expiresOn > today)
              }
              on={() => begin(k)}
            >
              {k === "buy" && <Plus size={14} />}{" "}
              {k === "dividend" ? "记现金分红" : `记${names[k]}`}
            </Act>
          ))}
        </div>
      )}
      {error && (
        <Callout tone="danger">
          {error}
          {open
            ? "。输入已保留，请核对后重试；如持仓已变化，请关闭后重新打开表单。"
            : "。请核对交易记录后重试；如持仓已变化，请刷新后再操作。"}
        </Callout>
      )}
      {uncertain && (
        <p role="status">
          这笔操作的结果仍待确认，输入和请求编号已固定。
          <Act d={busy} on={() => void recheck()}>
            再次核对原操作
          </Act>
        </p>
      )}
      {holding && (
        <FinancialHistory
          holding={holding}
          snapshot={snapshot}
          onUpdate={onUpdate}
          declaring={declaringSplit}
          onDeclareDone={() => onDeclareSplitDone?.()}
        />
      )}
      {open && !quarantined && (
        <form
          className="portfolio-form"
          aria-label={editing ? "编辑真实交易" : "录入真实交易"}
          onSubmit={(e) => (e.preventDefault(), void save())}
        >
          <div className="panel-title">
            <h3>
              {editing
                ? "编辑交易"
                : holding
                  ? `${holding.name} · ${names[draft.kind]}`
                  : newOption
                    ? `${newOption.name} · ${names[draft.kind]}`
                    : "记录第一笔真实买入"}
            </h3>
            <Act
              c="text-button"
              label="关闭交易录入"
              d={busy || uncertain}
              on={() =>
                drawer.confirmDiscard() && (drawer.markClean(), close())
              }
            >
              <X size={16} />
            </Act>
          </div>
          <fieldset className="holding-fields" disabled={busy || uncertain}>
            <div className="form-grid">
              {!holding && !newOption && (
                <>
                  <label>
                    <span>证券名称</span>
                    <Input
                      required
                      maxLength={200}
                      value={meta.name}
                      onChange={(e) =>
                        setMeta((m) => ({ ...m, name: e.target.value }))
                      }
                    />
                  </label>
                  <label>
                    <span>证券代码（选填）</span>
                    <Input
                      maxLength={80}
                      value={meta.symbol}
                      placeholder="例如：2020.HK"
                      onChange={(e) =>
                        setMeta((m) => ({ ...m, symbol: e.target.value }))
                      }
                    />
                  </label>
                  <label>
                    <span>资产类别</span>
                    <Sel
                      v={meta.assetClass}
                      on={(v) =>
                        setMeta((m) => ({
                          ...m,
                          assetClass: v as UserTypes.Holding["assetClass"],
                        }))
                      }
                      opts={["股票", "基金", "债券", "黄金", "其他"]}
                    />
                  </label>
                  <label>
                    <span>成交币种</span>
                    <Sel
                      v={meta.currency}
                      on={(v) => setMeta((m) => ({ ...m, currency: v }))}
                      opts={[...new Set([meta.currency, "CNY", "HKD", "USD"])]}
                    />
                  </label>
                </>
              )}
              {holding && (
                <label>
                  <span>交易类型</span>
                  <Sel
                    v={draft.kind}
                    opts={Object.entries(names).filter(([k]) =>
                      option ? k !== "dividend" : k !== "expire",
                    )}
                    on={(v) =>
                      setDraft((d) => ({
                        ...d,
                        kind: v as UserTypes.HoldingTradeKind,
                        grossAmount: "",
                        ...(v === "expire" && option ? expirePatch() : {}),
                      }))
                    }
                  />
                </label>
              )}
              {field("occurredOn", isDividend ? "分红到账日期" : "成交日期", {
                type: "date",
                required: true,
              })}
              {field("sequence", "当日顺序", { required: true })}
              {field("account", "账户 / 券商", {
                maxLength: 120,
                required: true,
              })}
              {!isDividend && (
                <>
                  {field("quantity", option ? "成交张数" : "成交数量", {
                    required: true,
                  })}
                  {!isExpiry &&
                    field(
                      "price",
                      `${option ? "每单位权利金" : "成交单价"}（${currency}）`,
                      { required: true },
                    )}
                </>
              )}
              <label>
                <span>{grossLabel}</span>
                <Input
                  aria-label={grossLabel}
                  inputMode="decimal"
                  disabled={isExpiry}
                  value={draft.grossAmount}
                  placeholder={
                    isDividend
                      ? "按分红单填写"
                      : gross || "数量 × 单价，按成交单核对"
                  }
                  onChange={(e) =>
                    setDraft((d) => ({ ...d, grossAmount: e.target.value }))
                  }
                />
              </label>
              {field("fees", `交易费用（${currency}）`)}
              {field("taxes", `税费（${currency}）`)}
            </div>
            <details className="holding-details">
              <summary>成交编号和备注（选填）</summary>
              <div className="form-grid">
                {field("externalId", "券商成交编号", { maxLength: 200 })}
                {field("note", "交易备注", { maxLength: 2000 })}
              </div>
            </details>
            {option && (
              <p className="section-intro">
                合约乘数 {option.multiplier}；成交额 = 张数 × 权利金 × 乘数。
              </p>
            )}
            <p className="trade-amount">
              {cash < 0 ? "实际支出" : "实际净收入"}{" "}
              <strong>
                <Money className="num">
                  {money(Math.abs(Number.isFinite(cash) ? cash : 0))}
                </Money>
              </strong>
              <small>
                成交 / 分红 <Money className="num">{money(gross)}</Money> · 费用{" "}
                <Money className="num">{money(draft.fees)}</Money> · 税费{" "}
                <Money className="num">{money(draft.taxes)}</Money>
              </small>
            </p>
            {holding && !trades.length && (
              <p className="section-intro">
                首次录入将按交易重建持仓并替换手工数量与成本。
              </p>
            )}
            <div className="form-actions">
              <Button
                type="primary"
                htmlType="submit"
                disabled={busy || !valid || uncertain}
              >
                {busy
                  ? "保存中…"
                  : editing
                    ? "保存修改并更新持仓"
                    : "保存交易并更新持仓"}
              </Button>
            </div>
          </fieldset>
        </form>
      )}
      {summary &&
        !hideSummary &&
        (!holding ||
          snapshot.accounting?.holdings[holding.id]?.usable !== false) && (
          <p className="trade-summary">
            持仓 {formatNumber(summary.quantity)} 单位 · 剩余成本{" "}
            <Money className="num">{money(summary.costBasis)}</Money> ·
            已结算盈亏{" "}
            <strong
              className={
                Number(summary.settledProfit) === 0
                  ? ""
                  : Number(summary.settledProfit) > 0
                    ? "gain"
                    : "loss"
              }
            >
              <Money className="num">
                {formatSigned(summary.settledProfit, money)}
              </Money>
            </strong>
          </p>
        )}
      {ordered.length > 0 && (
        <>
          <div className="table-scroll">
            <table className="trade-table">
              <thead>
                <tr>
                  {["日期", "类型 / 数量", "实际现金收支", "操作"].map((h) => (
                    <th key={h}>{h}</th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {visibleTrades.map((t) => (
                  <tr key={t.id}>
                    <td data-label="日期">{t.occurredOn}</td>
                    <td data-label="类型 / 数量">
                      {t.kind === "dividend" ? (
                        names[t.kind]
                      ) : (
                        <strong className={`trade-kind-${t.kind}`}>
                          {names[t.kind]}
                        </strong>
                      )}
                      {t.kind !== "dividend" && (
                        <small>
                          {formatNumber(t.quantity, 4)} ×{" "}
                          {formatNumber(t.price, 4)}
                        </small>
                      )}
                    </td>
                    <td data-label="实际现金收支">
                      <Money className="num">
                        {money(summary?.cashFlows[t.id] ?? "0")}
                      </Money>
                      {summary?.profits[t.id] !== undefined && (
                        <small>
                          卖出盈亏{" "}
                          <Money className="num">
                            {money(summary.profits[t.id])}
                          </Money>
                        </small>
                      )}
                    </td>
                    <td className="trade-actions">
                      <Act
                        c="text-button trade-edit"
                        d={actOff}
                        on={() => begin(t.kind, t)}
                      >
                        编辑交易
                      </Act>
                      <Act
                        c="text-button danger-text"
                        d={actOff}
                        on={() => void remove(t)}
                      >
                        删除交易
                      </Act>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          <nav className="trade-pagination" aria-label="交易明细分页">
            <span>
              共 {ordered.length} 条 · 最新在前 · 每页 {PAGE_SIZE} 条
            </span>
            <div>
              <Act
                c="secondary"
                d={currentPage === 1 || actOff}
                on={() => setPage(currentPage - 1)}
              >
                上一页
              </Act>
              <span aria-live="polite">
                第 {currentPage} / {pageCount} 页
              </span>
              <Act
                c="secondary"
                d={currentPage === pageCount || actOff}
                on={() => setPage(currentPage + 1)}
              >
                下一页
              </Act>
            </div>
          </nav>
        </>
      )}
      {!trades.length && holding && !open && (
        <p className="empty">
          还没有真实交易记录。请按券商成交单录入，不会自动生成期初或撤销记录。
        </p>
      )}
    </div>
  );
}
