import { Plus, Trash2 } from "lucide-react";
import { useEffect, useState, type InputHTMLAttributes } from "react";
import * as WatchApi from "../../api/watch";
import { Act, Sel, useDrawerControls } from "../../components/ui";
import { formatNumber, formatPercent } from "../../lib/format";
import * as GD from "./gridDraft";
const money = (v: string | null | undefined) =>
  v == null ? "—" : `¥${formatNumber(v)}`;
const yuan = (p: string) => `¥${formatNumber(p, 2, true)}`;
const shares = (n: number) => `${formatNumber(n, 0)} 股`;
const yieldLabel = (div: number | null, p: string) => {
  const v = GD.yieldText(div, p);
  return v ? `${v}%` : "—";
};
const unitLabel = (u: WatchApi.GridSizeUnit) =>
  u === "amount" ? "金额（元）" : "占配置 %";
const assumptions =
  "按各档价格成交，规模按 100 股向下取整；上涨时最多卖出本轮已买入的股数，未卖出部分按最高卖出档估值。收益率按累计投入计算，未计持有期分红、税费和滑点，不代表价格到达的概率。";
const DecInput = (p: InputHTMLAttributes<HTMLInputElement>) => (
  <input type="number" inputMode="decimal" step="0.01" {...p} />
);
function BudgetShare({ pct }: { pct: string | null }) {
  if (pct == null) return <>—</>;
  const v = Number(pct);
  return (
    <span className={v > 100 ? "grid-budget over" : "grid-budget"}>
      <span className="grid-budget-bar" aria-hidden="true">
        <i style={{ width: `${Math.min(v, 100)}%` }} />
      </span>
      {formatNumber(pct, 1)}%
    </span>
  );
}
function GridScenarios({
  plan,
  result,
}: {
  plan: WatchApi.WatchGridPlan;
  result: WatchApi.WatchGridProjection;
}) {
  if (!result.scenarios.length) return null;
  const cols = [
    "跌到",
    "累计投入",
    "占配置金额",
    "持仓均价",
    `回到基准价 ${yuan(plan.basePrice)}`,
    ...(result.topPrice ? [`涨到 ${yuan(result.topPrice)}`] : []),
  ];
  return (
    <div className="table-scroll">
      <table className="watch-events">
        <caption>跌到各买入档后的测算</caption>
        <thead>
          <tr>
            {cols.map((c) => (
              <th key={c}>{c}</th>
            ))}
          </tr>
        </thead>
        <tbody>
          {result.scenarios.map((s) => (
            <tr key={s.deepestPrice}>
              <td>{yuan(s.deepestPrice)}</td>
              <td>
                {money(s.investedAmount)}
                <small>{shares(s.boughtShares)}</small>
              </td>
              <td>
                <BudgetShare pct={s.budgetPct} />
              </td>
              <td>¥{formatNumber(s.averageCost, 3)}</td>
              <td>
                {money(s.baseProfit)}
                <small>{formatPercent(s.baseReturnPct)}</small>
              </td>
              {result.topPrice && (
                <td>
                  {money(s.topProfit)}
                  <small>
                    {formatPercent(s.topReturnPct!)}
                    {s.remainingShares > 0 &&
                      ` · 余 ${formatNumber(s.remainingShares, 0)} 股`}
                  </small>
                </td>
              )}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
export function WatchGrid({
  row,
  onEdit,
}: {
  row: WatchApi.WatchRow;
  onEdit: () => void;
}) {
  const plan = row.entry.gridPlan,
    result = row.gridProjection,
    dividend = GD.gridDividend(row);
  return (
    <section className="watch-detail-section" aria-label="股息网格">
      <div className="watch-section-title">
        <h3>股息网格</h3>
        <Act c="text-button" on={onEdit}>
          {plan ? "编辑网格方案" : "设置网格方案"}
        </Act>
      </div>
      {plan && result && (
        <>
          <p>
            标的配置金额 {money(plan.budget)}，基准价 {yuan(plan.basePrice)}
            {dividend
              ? `（股息率 ${yieldLabel(dividend, plan.basePrice)}）`
              : ""}
            。基准价以下买入，以上卖出。
          </p>
          <div className="table-scroll">
            <table className="watch-events">
              <caption>网格档位</caption>
              <thead>
                <tr>
                  {[
                    "方向",
                    "价格",
                    "股息率",
                    "股数",
                    "金额",
                    "累计投入占配置",
                  ].map((h) => (
                    <th key={h}>{h}</th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {result.levels.map((l) => (
                  <tr key={l.price}>
                    <td>{l.side === "buy" ? "买入" : "卖出"}</td>
                    <td>{yuan(l.price)}</td>
                    <td>{yieldLabel(dividend, l.price)}</td>
                    <td>{l.shares ? shares(l.shares) : "不足一手"}</td>
                    <td>{money(l.amount)}</td>
                    <td>
                      <BudgetShare pct={l.budgetPct} />
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          <GridScenarios plan={plan} result={result} />
          <p className="watch-meta">{assumptions}</p>
        </>
      )}
    </section>
  );
}
type DraftLevel = { price: string; yieldPct: string; size: string };
function convertSize(size: string, budget: number, to: WatchApi.GridSizeUnit) {
  const v = Number(size);
  if (!size.trim() || !(budget > 0) || !Number.isFinite(v)) return size;
  return String(
    Number(
      (to === "amount" ? (budget * v) / 100 : (v / budget) * 100).toFixed(2),
    ),
  );
}
function useGridPreview(plan: WatchApi.WatchGridPlan): {
  result?: WatchApi.WatchGridProjection;
  error?: string;
} {
  const [state, setState] = useState<{
    result?: WatchApi.WatchGridProjection;
    error?: string;
    key: string;
  }>({ key: "" });
  const key = JSON.stringify(plan),
    ready =
      Number(plan.budget) > 0 &&
      GD.cents(plan.basePrice) > 0 &&
      plan.levels.length > 0 &&
      plan.levels.every((l) => GD.cents(l.price) > 0 && l.size.trim() !== "");
  useEffect(() => {
    if (!ready) return;
    const ctrl = new AbortController(),
      timer = window.setTimeout(() => {
        WatchApi.previewWatchGrid(
          JSON.parse(key) as WatchApi.WatchGridPlan,
          ctrl.signal,
        )
          .then((result) => setState({ key, result }))
          .catch(
            (e: Error) =>
              !ctrl.signal.aborted && setState({ key, error: e.message }),
          );
      }, 300);
    return () => (window.clearTimeout(timer), ctrl.abort());
  }, [key, ready]);
  return ready && state.key === key ? state : {};
}
export function WatchGridEditor(p: {
  plan: WatchApi.WatchGridPlan | undefined;
  dividend: number | null;
  close: number | null;
  busy: boolean;
  onEdited: () => void;
  onCancel: () => void;
  onSave: (plan: WatchApi.WatchGridPlan | null) => Promise<boolean>;
}) {
  const drawer = useDrawerControls(),
    [budget, setBudget] = useState(p.plan?.budget ?? ""),
    [basePrice, setBasePrice] = useState(
      p.plan?.basePrice ?? (p.close ? p.close.toFixed(2) : ""),
    ),
    [sizeUnit, setSizeUnit] = useState<WatchApi.GridSizeUnit>(
      p.plan?.sizeUnit ?? "budgetPct",
    ),
    [levels, setLevels] = useState<DraftLevel[]>(
      () =>
        p.plan?.levels.map((l) => ({
          price: l.price,
          yieldPct: GD.yieldText(p.dividend, l.price),
          size: l.size === "0" ? "" : l.size,
        })) ?? [],
    ),
    [generator, setGenerator] = useState<
      Omit<GD.PriceGridGenerator, "basePrice">
    >({
      stepUnit: "pct",
      step: "5",
      down: "4",
      up: "2",
      buySize: "",
      sellSize: "",
    }),
    [error, setError] = useState(""),
    [confirmGenerate, setConfirmGenerate] = useState(false);
  const draft: WatchApi.WatchGridPlan = {
      budget,
      basePrice,
      sizeUnit,
      levels: levels.map((l) => ({ price: l.price, size: l.size || "0" })),
    },
    preview = useGridPreview(draft),
    edited = () => (setError(""), setConfirmGenerate(false), p.onEdited()),
    updateLevel = (idx: number, change: Partial<DraftLevel>) => (
      setLevels(levels.map((l, i) => (i === idx ? { ...l, ...change } : l))),
      edited()
    ),
    save = async (val: WatchApi.WatchGridPlan | null) => {
      if (await p.onSave(val)) drawer.markClean();
    },
    generate = () => {
      try {
        const next = GD.generatePriceLevels({ ...generator, basePrice });
        if (levels.length && !confirmGenerate) return setConfirmGenerate(true);
        setLevels(
          next.map((l) => ({
            ...l,
            yieldPct: GD.yieldText(p.dividend, l.price),
          })),
        );
        edited();
      } catch (e) {
        setError((e as Error).message);
      }
    };
  const base = GD.cents(basePrice),
    deepest = preview.result?.scenarios.at(-1);
  return (
    <form
      className="watch-editor watch-grid-editor"
      onSubmit={(e) => {
        e.preventDefault();
        const prices = levels.map((l) => GD.cents(l.price));
        if (
          prices.some((v) => !(v > 0) || v === base) ||
          new Set(prices).size !== prices.length
        )
          return setError("档位价格须互不重复且不等于基准价。");
        if (!levels.some((l, i) => prices[i] < base && Number(l.size) > 0))
          return setError("至少在基准价以下设置一档买入规模。");
        void save(draft);
      }}
    >
      <div className="form-grid">
        <label>
          标的配置金额（元）
          <DecInput
            min="0.01"
            max="1000000000000"
            required
            value={budget}
            disabled={p.busy}
            onChange={(e) => (setBudget(e.target.value), edited())}
          />
        </label>
        <label>
          基准价（元）
          <DecInput
            min="0.01"
            required
            value={basePrice}
            disabled={p.busy}
            onChange={(e) => (setBasePrice(e.target.value), edited())}
          />
          <small>
            {p.dividend
              ? `股息率 ${yieldLabel(p.dividend, basePrice)}`
              : "暂无有效分红，只能按价格设置档位"}
          </small>
        </label>
      </div>
      <details className="watch-grid-generator" open={!p.plan}>
        <summary>批量生成</summary>
        <fieldset disabled={p.busy}>
          <div className="form-grid">
            <label>
              档距方式
              <Sel
                v={generator.stepUnit}
                on={(v) => (
                  setGenerator({
                    ...generator,
                    stepUnit: v as "pct" | "price",
                  }),
                  edited()
                )}
                opts={[
                  ["pct", "按比例（%）"],
                  ["price", "按价差（元）"],
                ]}
              />
            </label>
            {(
              [
                [
                  "step",
                  generator.stepUnit === "pct"
                    ? "每档相差 %"
                    : "每档相差（元）",
                ],
                ["down", "向下档数"],
                ["up", "向上档数"],
                ["buySize", `每档买入 ${unitLabel(sizeUnit)}`],
                ["sellSize", `每档卖出 ${unitLabel(sizeUnit)}`],
              ] as const
            ).map(([key, label]) => (
              <label key={key}>
                {label}
                <DecInput
                  min="0"
                  step={key === "down" || key === "up" ? 1 : 0.01}
                  value={generator[key]}
                  onChange={(e) => (
                    setGenerator({ ...generator, [key]: e.target.value }),
                    edited()
                  )}
                />
              </label>
            ))}
          </div>
          <Act c="secondary" on={generate}>
            {confirmGenerate ? "确认替换现有档位" : "生成网格"}
          </Act>
          {confirmGenerate && (
            <p role="status">生成将替换当前档位；请再次点击确认替换。</p>
          )}
        </fieldset>
      </details>
      {error && <p role="alert">{error}</p>}
      <div className="watch-grid-toolbar">
        <label>
          规模单位
          <Sel
            v={sizeUnit}
            d={p.busy}
            opts={[
              ["budgetPct", "占配置金额 %"],
              ["amount", "金额（元）"],
            ]}
            on={(v) => {
              const next = v as WatchApi.GridSizeUnit;
              setLevels(
                levels.map((l) => ({
                  ...l,
                  size: convertSize(l.size, Number(budget), next),
                })),
              );
              setSizeUnit(next);
              edited();
            }}
          />
        </label>
        {deepest && (
          <span role="status">
            全部买入档累计投入 {money(deepest.investedAmount)}，占配置{" "}
            <BudgetShare pct={deepest.budgetPct} />
          </span>
        )}
        {preview.error && <span className="danger-text">{preview.error}</span>}
      </div>
      <div className="table-scroll">
        <table className="watch-events watch-grid-inputs">
          <thead>
            <tr>
              {[
                "方向",
                "价格（元）",
                "股息率 %",
                unitLabel(sizeUnit),
                "股数",
                "金额",
                "累计投入占配置",
              ].map((h) => (
                <th key={h}>{h}</th>
              ))}
              <th>
                <span className="sr-only">操作</span>
              </th>
            </tr>
          </thead>
          <tbody>
            {levels.map((level, i) => {
              const price = GD.cents(level.price),
                side =
                  !(price > 0) || !(base > 0) || price === base
                    ? "—"
                    : price < base
                      ? "买入"
                      : "卖出",
                res = preview.result?.levels.find(
                  (l) => GD.cents(l.price) === price,
                );
              return (
                <tr key={i}>
                  <td>{side}</td>
                  <td>
                    <DecInput
                      min="0.01"
                      required
                      aria-label={`第 ${i + 1} 档价格`}
                      value={level.price}
                      disabled={p.busy}
                      onChange={(e) =>
                        updateLevel(i, {
                          price: e.target.value,
                          yieldPct: GD.yieldText(p.dividend, e.target.value),
                        })
                      }
                    />
                  </td>
                  <td>
                    <DecInput
                      min="0.01"
                      max="100"
                      aria-label={`第 ${i + 1} 档股息率`}
                      value={level.yieldPct}
                      disabled={p.busy || !p.dividend}
                      onChange={(e) =>
                        updateLevel(i, {
                          yieldPct: e.target.value,
                          price:
                            GD.priceAtYield(p.dividend, e.target.value) ||
                            level.price,
                        })
                      }
                    />
                  </td>
                  <td>
                    <DecInput
                      min="0"
                      aria-label={`第 ${i + 1} 档规模`}
                      value={level.size}
                      disabled={p.busy}
                      onChange={(e) => updateLevel(i, { size: e.target.value })}
                    />
                  </td>
                  <td>
                    {!res
                      ? "—"
                      : res.shares
                        ? shares(res.shares)
                        : Number(level.size) > 0
                          ? "不足一手"
                          : "—"}
                  </td>
                  <td>{money(res?.amount)}</td>
                  <td>
                    <BudgetShare pct={res?.budgetPct ?? null} />
                  </td>
                  <td>
                    <Act
                      c="icon-button danger-text"
                      label="删除"
                      title="删除"
                      d={p.busy}
                      on={() => (
                        setLevels(levels.filter((_, k) => k !== i)),
                        edited()
                      )}
                    >
                      <Trash2 size={15} />
                    </Act>
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
      {!levels.length && (
        <p className="watch-meta">通过批量生成或添加档位开始设置网格。</p>
      )}
      <Act
        c="secondary"
        d={p.busy || levels.length >= 100}
        on={() => (
          setLevels([...levels, { price: "", yieldPct: "", size: "" }]),
          edited()
        )}
      >
        <Plus size={16} />
        添加
      </Act>
      {preview.result && (
        <>
          <GridScenarios plan={draft} result={preview.result} />
          <p className="watch-meta">{assumptions}</p>
        </>
      )}
      <div className="form-actions">
        {p.plan && (
          <Act
            c="text-button danger"
            d={p.busy}
            on={() =>
              window.confirm("清除该公司的网格方案？") && void save(null)
            }
          >
            清除网格方案
          </Act>
        )}
        <Act
          c="secondary"
          d={p.busy}
          on={() =>
            drawer.confirmDiscard() && (drawer.markClean(), p.onCancel())
          }
        >
          取消
        </Act>
        <Act c="primary" submit d={p.busy}>
          保存
        </Act>
      </div>
    </form>
  );
}
