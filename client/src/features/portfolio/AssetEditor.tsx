import { useRef, useState } from "react";
import * as PortfolioApi from "../../api/portfolio";
import { Button, Input, PrivateNumberInput, Sel } from "../../components/ui";
import { localDateValue } from "../../lib/dates";
import type { Holding, Snapshot } from "../../types/user";
const CCYS = ["CNY", "USD", "HKD", "EUR", "JPY", "GBP"];
const CLASSES = ["股票", "基金", "债券", "黄金", "其他"];
const hasDet = (h: Omit<Holding, "id">) =>
  [h.costPrice, h.quantity, h.currentPrice].some((v) => v != null);
const exactOf = (h: Omit<Holding, "id">) =>
  h.exactValues ?? {
    marketValue: String(h.marketValue),
    costBasis: String(h.costBasis),
    quantity: h.quantity == null ? null : String(h.quantity),
    costPrice: h.costPrice == null ? null : String(h.costPrice),
    currentPrice: h.currentPrice == null ? null : String(h.currentPrice),
  };
const validDet = (h: Omit<Holding, "id">) =>
  !hasDet(h) ||
  (h.quantity != null &&
    (h.currentPrice != null || (h.symbol.trim() !== "" && h.quantity > 0)) &&
    [h.costPrice, h.quantity, h.currentPrice].every(
      (v) => v == null || (Number.isFinite(v) && v >= 0 && v <= 1e15),
    ));
export function AssetEditor(p: {
  snapshot: Snapshot;
  initial: Holding;
  busy: boolean;
  run: (task: () => Promise<void>) => Promise<void>;
  cashAttemptId: (key: string) => string;
  onUpdate: (snapshot: Snapshot) => void;
  onSaved: (message: string) => void;
}) {
  const { snapshot, initial, busy, run, cashAttemptId, onUpdate, onSaved } = p;
  const cashRec = snapshot.cashBalances?.find(
    (b) => b.holdingId === initial.id,
  );
  const initDate =
    initial.assetClass === "现金"
      ? initial.id
        ? (cashRec?.confirmedOn ?? initial.valuationDate)
        : initial.valuationDate || localDateValue(new Date())
      : initial.valuationDate;
  const [editing, setEditing] = useState<Holding>(() =>
      initial.assetClass === "现金"
        ? { ...initial, valuationDate: initDate }
        : initial,
    ),
    [amount, setAmount] = useState(() =>
      initial.assetClass === "现金" && !initial.id
        ? ""
        : (cashRec?.amount ?? String(initial.marketValue)),
    ),
    [cost, setCost] = useState(
      initial.costBasis > 0 ? String(initial.costBasis) : "",
    ),
    cashRev = useRef(snapshot.holdingRevisions?.[initial.id] ?? ""),
    cash = editing.assetClass === "现金",
    cashMetaChanged =
      cash &&
      (editing.name.trim() !== initial.name.trim() ||
        editing.currency !== initial.currency ||
        editing.valuationDate !== initDate),
    tradeManaged = Boolean(
      snapshot.holdingTrades?.some((t) => t.holdingId === editing.id),
    ),
    manualAmt = cash || Boolean(editing.id && !hasDet(editing)),
    today = localDateValue(new Date()),
    inRange = (n: number) => Number.isFinite(n) && n >= 0 && n <= 1e15,
    valid = Boolean(
      editing.name.trim() &&
      (manualAmt ? amount.trim() : hasDet(editing)) &&
      validDet(editing) &&
      inRange(editing.marketValue) &&
      inRange(editing.costBasis) &&
      (cash
        ? !editing.valuationDate || editing.valuationDate <= today
        : editing.valuationDate && editing.valuationDate <= today),
    );
  const patch = (u: Partial<Holding>) =>
    setEditing((cur) => ({ ...cur, ...u }));
  const patchFx = (u: Partial<Holding>) =>
    patch({ ...u, fxRateToBase: null, fxRateSource: "", fxRateObservedOn: "" });
  const save = () => {
    if (busy || !valid) return;
    void run(async () => {
      const { id, ...values } = editing;
      if (id && cash && !cashMetaChanged)
        onUpdate(
          await PortfolioApi.updateHoldingAmount(
            id,
            amount,
            cashRev.current,
            cashAttemptId(JSON.stringify([id, amount, cashRev.current])),
          ),
        );
      else {
        const input = {
          ...values,
          name: values.name.trim(),
          ...(cash
            ? { cashAmount: amount }
            : {
                exactValues: {
                  ...exactOf(editing),
                  ...(manualAmt ? { marketValue: amount || "0" } : {}),
                  ...(!tradeManaged && editing.costPrice == null
                    ? { costBasis: cost || "0" }
                    : {}),
                },
              }),
        };
        onUpdate(
          id
            ? await PortfolioApi.updateHolding(id, input)
            : await PortfolioApi.saveHolding(input),
        );
      }
      onSaved(cash ? "存款账户已保存" : "持仓已保存");
    });
  };
  const ccyField = (d?: boolean) => (
    <label>
      <span>币种</span>
      <Sel
        d={d}
        v={editing.currency}
        on={(v) => patchFx({ currency: v })}
        opts={[...new Set([...CCYS, editing.currency])]}
      />
    </label>
  );
  const dateField = (label: string, req?: boolean) => (
    <label>
      <span>{label}</span>
      <Input
        required={req}
        type="date"
        max={today}
        value={editing.valuationDate}
        onChange={(e) => patchFx({ valuationDate: e.target.value })}
      />
    </label>
  );
  const updDet = (
    k: "costPrice" | "quantity" | "currentPrice",
    raw: string,
  ) => {
    const d = { ...editing, [k]: raw === "" ? null : Number(raw) };
    const next: Holding = {
      ...d,
      marketValue:
        d.quantity != null && d.currentPrice != null
          ? d.quantity * d.currentPrice
          : d.marketValue,
      costBasis: tradeManaged
        ? editing.costBasis
        : d.quantity != null && d.costPrice != null
          ? d.quantity * d.costPrice
          : d.costBasis,
      exactValues: { ...exactOf(editing), [k]: raw || null },
    };
    setEditing(next);
    setAmount(String(next.marketValue));
    setCost(next.costBasis === 0 ? "" : String(next.costBasis));
  };
  return (
    <form
      className="portfolio-form asset-editor"
      onSubmit={(e) => (e.preventDefault(), save())}
    >
      <fieldset className="holding-fields" disabled={busy}>
        <div className="form-grid">
          <label>
            <span>{cash ? "账户名称" : "名称"}</span>
            <Input
              autoFocus
              required
              maxLength={cash ? 200 : undefined}
              value={editing.name}
              placeholder={
                cash
                  ? "例如：微信零钱、招商银行、公积金账户"
                  : "例如：工资卡、某只基金"
              }
              onChange={(e) => patch({ name: e.target.value })}
            />
          </label>
          {cash ? (
            ccyField()
          ) : (
            <>
              <label>
                <span>证券代码（自动价格，选填）</span>
                <Input
                  value={editing.symbol}
                  placeholder="AAPL / 0700.HK / 600519.SS / 000001.SZ"
                  onChange={(e) => patch({ symbol: e.target.value })}
                />
              </label>
              {(
                [
                  ["costPrice", "成本价（选填）", editing.currency],
                  ["quantity", "持仓数", "份 / 股 / 单位"],
                  ["currentPrice", "当前价格", editing.currency],
                ] as const
              ).map(([k, label, unit]) => (
                <label key={k}>
                  <span>{label}</span>
                  <div className="input-affix">
                    <PrivateNumberInput
                      data-money-input={k !== "quantity" || undefined}
                      type="number"
                      inputMode="decimal"
                      min={0}
                      max={1e15}
                      step="any"
                      readOnly={tradeManaged && k !== "currentPrice"}
                      value={editing.exactValues?.[k] ?? editing[k] ?? ""}
                      placeholder={
                        k === "currentPrice" && editing.symbol.trim()
                          ? "留空自动获取日收盘价"
                          : "手动输入"
                      }
                      onChange={(e) => updDet(k, e.target.value)}
                    />
                    <i>{unit}</i>
                  </div>
                </label>
              ))}
            </>
          )}
          <label>
            <span>{cash ? "当前金额" : "当前市值"}</span>
            <div className="input-affix">
              <i>{editing.currency}</i>
              <PrivateNumberInput
                data-money-input="true"
                type="number"
                required={manualAmt}
                readOnly={!manualAmt}
                min={0}
                max={1e15}
                inputMode="decimal"
                step="any"
                placeholder={
                  manualAmt ? "手动输入" : "根据持仓数和当前价格自动计算"
                }
                value={
                  manualAmt
                    ? amount
                    : editing.quantity != null && editing.currentPrice != null
                      ? String(editing.quantity * editing.currentPrice)
                      : ""
                }
                onChange={(e) => (
                  setAmount(e.target.value),
                  patch({ marketValue: Number(e.target.value) })
                )}
              />
            </div>
          </label>
          {cash ? (
            dateField("核对日期")
          ) : (
            <div className="asset-cost-field">
              <label>
                <span>持仓总成本（选填）</span>
                <div className="input-affix">
                  <i>{editing.currency}</i>
                  <PrivateNumberInput
                    data-money-input="true"
                    type="number"
                    min={0}
                    max={1e15}
                    inputMode="decimal"
                    step="any"
                    placeholder="未填写"
                    readOnly={tradeManaged || editing.costPrice != null}
                    value={
                      editing.costPrice != null
                        ? exactOf(editing).costBasis
                        : cost
                    }
                    onChange={(e) => (
                      setCost(e.target.value),
                      patch({ costBasis: Number(e.target.value) })
                    )}
                  />
                </div>
              </label>
            </div>
          )}
        </div>
        {!cash && (
          <details className="holding-details">
            <summary>
              币种、日期等（{editing.valuationDate} / {editing.currency}）
            </summary>
            <div className="form-grid">
              {ccyField(tradeManaged)}
              {dateField("余额日期", true)}
              <label>
                <span>类别</span>
                <Sel
                  d={tradeManaged}
                  v={editing.assetClass}
                  on={(v) => patch({ assetClass: v as Holding["assetClass"] })}
                  opts={CLASSES}
                />
              </label>
            </div>
          </details>
        )}
        <div className="form-actions">
          <Button type="primary" htmlType="submit" disabled={busy || !valid}>
            {busy ? "保存中…" : "保存这笔资产"}
          </Button>
        </div>
      </fieldset>
    </form>
  );
}
