import {
  Act,
  Callout,
  Money,
  Sel,
  useDrawerControls,
} from "../../components/ui";
import { isPendingFinancialRequest } from "../../api/portfolio/financialRequest";
import { useEffect, useRef, useState } from "react";
import type { Holding, OptionContract, Snapshot } from "../../types/user";
import { HoldingTrades } from "./HoldingTrades";
import { updateOptionPrice } from "../../api/portfolio";
import { formatMoney, formatSigned } from "../../lib/format";
import { localDateValue } from "../../lib/dates";
import { useHoldingRemoval } from "./useHoldingRemoval";
export function StockOptions({
  snapshot,
  stock,
  disabled,
  openAdd = false,
  onAddClosed,
  onEditingChange,
  onUpdate,
  flash,
}: {
  snapshot: Snapshot;
  stock: Holding;
  disabled: boolean;
  openAdd?: boolean;
  onAddClosed?: () => void;
  onEditingChange: (editing: boolean) => void;
  onUpdate: (s: Snapshot) => void;
  flash: (message: string) => void;
}) {
  const [adding, setAdding] = useState(openAdd),
    [prepared, setPrepared] = useState<{
      contract: OptionContract;
      name: string;
      currency: string;
    } | null>(null),
    [selected, setSelected] = useState(""),
    [tradeEditing, setTradeEditing] = useState(false),
    [working, setWorking] = useState(false),
    [error, setError] = useState(""),
    [uncertain, setUncertain] = useState(false),
    [contract, setContract] = useState<OptionContract>({
      underlyingId: stock.id,
      account: snapshot.holdingTradeSummaries?.[stock.id]?.account ?? "",
      optionType: "call",
      side: "long",
      strike: "",
      expiresOn: "",
      multiplier: "100",
    }),
    [quote, setQuote] = useState<{
      id: string;
      requestId: string;
      expectedRevision: string;
      price: string;
      observedOn: string;
    } | null>(null);
  const pending = useRef(false),
    drawer = useDrawerControls(),
    removal = useHoldingRemoval({
      snapshot,
      onUpdate,
      flash,
      setWorking,
      setError,
      onRemoved: () => setSelected(""),
    });
  useEffect(() => {
    if (openAdd) (setAdding(true), setSelected(""));
  }, [openAdd]);
  const locked =
    disabled || working || tradeEditing || uncertain || removal.uncertain;
  useEffect(() => {
    onEditingChange(
      adding || tradeEditing || working || quote != null || removal.uncertain,
    );
    return () => onEditingChange(false);
  }, [
    adding,
    tradeEditing,
    working,
    quote,
    removal.uncertain,
    onEditingChange,
  ]);
  useEffect(() => {
    drawer.setBusy(working || uncertain || removal.uncertain);
    return () => drawer.setBusy(false);
  }, [working, uncertain, removal.uncertain, drawer]);
  const options = Object.entries(snapshot.optionContracts ?? {}).filter(
      ([, c]) => c.underlyingId === stock.id,
    ),
    totals = snapshot.stockOptionTotals?.[stock.id],
    active = snapshot.holdings.find((h) => h.id === selected);
  const money = (v: string | number | null | undefined) =>
    v == null ? "待补" : formatMoney(v, stock.currency);
  const signed = (usable: boolean | undefined, v: string | null | undefined) =>
    usable ? formatSigned(v!, (n) => money(String(n))) : "待核对";
  async function saveQuote() {
    if (!quote || pending.current) return;
    pending.current = true;
    setWorking(true);
    setError("");
    try {
      const { id, ...input } = quote;
      onUpdate(await updateOptionPrice(id, input));
      setQuote(null);
      setUncertain(false);
      drawer.markClean();
      flash("期权权利金与盈亏已更新");
    } catch (e) {
      setUncertain(isPendingFinancialRequest(e));
      setError(String(e));
    } finally {
      pending.current = false;
      setWorking(false);
    }
  }
  if (
    !options.length &&
    !adding &&
    !prepared &&
    !quote &&
    !totals &&
    !error &&
    !removal.uncertain
  )
    return null;
  const setC = <K extends keyof OptionContract>(k: K, v: OptionContract[K]) =>
    setContract((c) => ({ ...c, [k]: v }));
  const closeAdd = () => (setPrepared(null), setAdding(false), onAddClosed?.());
  return (
    <section aria-label="股票关联期权">
      {totals && (
        <dl className="detail-grid">
          {(
            [
              [
                "股票及期权净市值",
                totals.usable ? money(totals.marketValue) : "待核对",
              ],
              ["合计浮动盈亏", signed(totals.usable, totals.unrealizedProfit)],
              ["合计已结算盈亏", signed(totals.usable, totals.settledProfit)],
              [
                "其中期权已结算盈亏",
                signed(totals.usable, totals.optionSettledProfit),
              ],
            ] as const
          ).map(([label, val]) => (
            <div key={label}>
              <dt>{label}</dt>
              <dd>
                <Money className="num">{val}</Money>
              </dd>
            </div>
          ))}
        </dl>
      )}
      {error && <Callout tone="danger">{error}</Callout>}
      {removal.uncertain && (
        <Act d={working} on={() => void removal.reconcile()}>
          核对期权删除结果
        </Act>
      )}
      {options.length > 0 && !adding && !quote && (
        <Act
          c="secondary"
          d={locked}
          on={() => (setAdding(true), setSelected(""))}
        >
          添加期权合约
        </Act>
      )}
      {adding && !prepared && (
        <form
          aria-label="添加期权合约"
          onSubmit={(e) => {
            e.preventDefault();
            setPrepared({
              contract: { ...contract, account: contract.account.trim() },
              currency: stock.currency,
              name: `${[...stock.name].slice(0, 100).join("")} ${contract.expiresOn} ${contract.strike} ${contract.optionType === "call" ? "认购" : "认沽"} ${contract.side === "long" ? "多头" : "空头"}`,
            });
          }}
        >
          <fieldset className="holding-fields" disabled={disabled}>
            <div className="form-grid">
              <label>
                期权账户 / 券商
                <input
                  required
                  maxLength={120}
                  value={contract.account}
                  onChange={(e) => setC("account", e.target.value)}
                />
              </label>
              <label>
                期权类型
                <Sel
                  v={contract.optionType}
                  on={(v) =>
                    setC("optionType", v as OptionContract["optionType"])
                  }
                  opts={[
                    ["call", "认购 Call"],
                    ["put", "认沽 Put"],
                  ]}
                />
              </label>
              <label>
                持仓方向
                <Sel
                  v={contract.side}
                  on={(v) => setC("side", v as OptionContract["side"])}
                  opts={[
                    ["long", "多头（买方）"],
                    ["short", "空头（卖方）"],
                  ]}
                />
              </label>
              <label>
                行权价（{stock.currency}）
                <input
                  required
                  inputMode="decimal"
                  pattern="[0-9]+([.][0-9]{1,8})?"
                  value={contract.strike}
                  onChange={(e) => setC("strike", e.target.value)}
                />
              </label>
              <label>
                到期日
                <input
                  required
                  type="date"
                  value={contract.expiresOn}
                  onChange={(e) => setC("expiresOn", e.target.value)}
                />
              </label>
              <label>
                合约乘数
                <input
                  required
                  type="number"
                  min="1"
                  max="1000000"
                  step="1"
                  value={contract.multiplier}
                  onChange={(e) => setC("multiplier", e.target.value)}
                />
              </label>
            </div>
            <Act c="primary" submit>
              下一步：记录开仓
            </Act>{" "}
            <Act on={() => (closeAdd(), drawer.markClean())}>取消添加期权</Act>
          </fieldset>
        </form>
      )}
      {prepared && (
        <HoldingTrades
          key={JSON.stringify(prepared)}
          snapshot={snapshot}
          newOption={prepared}
          onEditingChange={setTradeEditing}
          onUpdate={onUpdate}
          flash={flash}
          onClose={closeAdd}
        />
      )}
      {options.length > 0 && (
        <div className="table-scroll">
          <table>
            <thead>
              <tr>
                {[
                  "合约",
                  "未平仓张数",
                  "净市值",
                  "浮动盈亏",
                  "已结算盈亏",
                  "操作",
                ].map((h) => (
                  <th key={h}>{h}</th>
                ))}
              </tr>
            </thead>
            <tbody>
              {options.map(([id, c]) => {
                const h = snapshot.holdings.find((item) => item.id === id)!,
                  ex = snapshot.accounting?.holdings[id],
                  actDis = locked || adding || !!quote;
                return (
                  <tr key={id}>
                    <td>
                      {c.expiresOn} · {c.strike}{" "}
                      {c.optionType === "call" ? "认购" : "认沽"} ·{" "}
                      {c.side === "long" ? "多头" : "空头"}
                      <small>
                        {c.account} · 乘数 {c.multiplier}
                      </small>
                    </td>
                    <td>
                      {snapshot.holdingTradeSummaries?.[id]?.quantity ?? "0"}
                    </td>
                    <td>
                      <Money className="num">
                        {ex?.usable ? money(ex.marketValue) : "待核对"}
                      </Money>
                    </td>
                    <td>
                      <Money className="num">
                        {signed(ex?.usable, ex?.unrealizedProfit)}
                      </Money>
                    </td>
                    <td>
                      <Money className="num">
                        {signed(ex?.usable, ex?.settledProfit)}
                      </Money>
                    </td>
                    <td>
                      <Act
                        d={actDis}
                        on={() => setSelected(selected === id ? "" : id)}
                      >
                        期权交易明细
                      </Act>
                      <Act
                        d={actDis}
                        on={() =>
                          setQuote({
                            id,
                            requestId: crypto.randomUUID(),
                            expectedRevision:
                              snapshot.holdingRevisions?.[id] ?? "",
                            price: ex?.currentPrice ?? "",
                            observedOn: localDateValue(new Date()),
                          })
                        }
                      >
                        更新期权报价
                      </Act>
                      <Act d={actDis} on={() => void removal.remove(h, locked)}>
                        删除期权合约
                      </Act>
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      )}
      {quote && (
        <form
          aria-label="更新期权报价"
          onSubmit={(e) => (e.preventDefault(), void saveQuote())}
        >
          <fieldset disabled={working || uncertain} className="holding-fields">
            <div className="form-grid">
              <label>
                当前每单位权利金（{stock.currency}）
                <input
                  required
                  inputMode="decimal"
                  pattern="[0-9]+([.][0-9]{1,8})?"
                  value={quote.price}
                  onChange={(e) =>
                    setQuote({ ...quote, price: e.target.value })
                  }
                />
              </label>
              <label>
                报价日期
                <input
                  required
                  type="date"
                  max={localDateValue(new Date())}
                  value={quote.observedOn}
                  onChange={(e) =>
                    setQuote({ ...quote, observedOn: e.target.value })
                  }
                />
              </label>
            </div>
            <Act submit>保存期权报价</Act>{" "}
            <Act on={() => (setQuote(null), drawer.markClean())}>取消报价</Act>
          </fieldset>
          {uncertain && (
            <Act d={working} on={() => void saveQuote()}>
              核对原报价保存结果
            </Act>
          )}
        </form>
      )}
      {active && !adding && (
        <fieldset
          disabled={disabled || working || !!quote}
          className="holding-trades-controls"
        >
          <h4>{active.name}</h4>
          <HoldingTrades
            key={active.id}
            snapshot={snapshot}
            holding={active}
            onEditingChange={setTradeEditing}
            onUpdate={onUpdate}
            flash={flash}
          />
        </fieldset>
      )}
    </section>
  );
}
