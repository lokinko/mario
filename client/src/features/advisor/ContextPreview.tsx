import { Badge, DataStamp, Money } from "../../components/ui";
import * as Fmt from "../../lib/format";
import type { AnalysisPreview } from "../../types/ai";
const memKind: Record<string, string> = {
  preference: "偏好",
  viewpoint: "观点",
  context: "背景",
};
const asObj = (v: unknown): Record<string, unknown> | null =>
  v && typeof v === "object" && !Array.isArray(v)
    ? (v as Record<string, unknown>)
    : null;
const asText = (v: unknown): string | undefined =>
  typeof v === "string"
    ? v.trim() || undefined
    : typeof v === "number" && Number.isFinite(v)
      ? String(v)
      : undefined;
const numOr = (s?: string) => (s != null ? Number(s) : -Infinity);
const SUMMARY_MONEY: [string, string][] = [
  ["portfolioValue", "总资产"],
  ["investmentValue", "投资资产"],
  ["cashValue", "存款与现金"],
  ["monthlyIncome", "月收入"],
  ["monthlyExpense", "月支出"],
  ["monthlySurplus", "月结余"],
];
export function ContextPreview({
  preview,
  previousQuestionCount,
}: {
  preview: AnalysisPreview;
  previousQuestionCount: number;
}) {
  const payload = asObj(preview.payload) ?? {},
    question = asText(payload.question),
    prevTurn = asObj(payload.previousTurn),
    previousQuestion = asText(prevTurn?.question),
    earlierQuestions = Array.isArray(prevTurn?.earlierQuestions)
      ? prevTurn.earlierQuestions
          .map(asText)
          .filter((x): x is string => Boolean(x))
      : [],
    facts = asObj(payload.facts),
    sumObj = asObj(facts?.summary),
    baseCur = asText(sumObj?.baseCurrency) ?? "CNY",
    summaryItems: { label: string; value: string; money?: boolean }[] = [];
  if (sumObj) {
    const pushM = (k: string, label: string, suf = "") => {
      const v = asText(sumObj[k]);
      if (v != null)
        summaryItems.push({
          label,
          value: `${Fmt.formatMoney(v, baseCur)}${suf}`,
          money: true,
        });
    };
    SUMMARY_MONEY.forEach(([k, l]) => pushM(k, l));
    const em = asText(sumObj.emergencyMonths);
    pushM(
      "emergencyFund",
      "备用金",
      em ? `（${Fmt.formatNumber(em, 2)} 个月）` : "",
    );
    pushM("liabilities", "负债");
    const h = asText(sumObj.horizonYears),
      dd = asText(sumObj.maxDrawdownPct);
    if (h != null) summaryItems.push({ label: "投资期限", value: `${h} 年` });
    if (dd != null)
      summaryItems.push({
        label: "可承受最大回撤",
        value: `${Fmt.formatNumber(dd, 2)}%`,
      });
  }
  const holdings = Object.entries(asObj(facts?.holdings) ?? {})
    .flatMap(([id, e]) => {
      const o = asObj(e);
      return o
        ? [
            {
              id,
              name: asText(o.name) ?? id,
              symbol: asText(o.symbol) ?? "",
              currency: asText(o.currency) ?? "CNY",
              currentQuantity: asText(o.currentQuantity),
              quantityUnit: asText(o.quantityUnit),
              contract: asText(o.contract),
              costBasis: asText(o.costBasis),
              marketValue: asText(o.marketValue),
              unrealizedProfit: asText(o.unrealizedProfit),
              weightPct: asText(o.weightPct),
            },
          ]
        : [];
    })
    .sort(
      (a, b) =>
        numOr(b.weightPct) - numOr(a.weightPct) ||
        numOr(b.marketValue) - numOr(a.marketValue) ||
        a.name.localeCompare(b.name, "zh-CN"),
    );
  const evidence = Array.isArray(payload.researchEvidence)
    ? payload.researchEvidence.flatMap((e, i) => {
        const o = asObj(e);
        return o
          ? [
              {
                id: asText(o.id) ?? `e-${i}`,
                title: asText(o.title),
                assetName: asText(o.assetName),
                asOfDate: asText(o.asOfDate),
                publisher: asText(o.publisher),
                claim: asText(o.claim),
              },
            ]
          : [];
      })
    : [];
  const rawNotes = asObj(payload.memory)?.notes;
  const memory = Array.isArray(rawNotes)
    ? rawNotes.flatMap((e) => {
        const o = asObj(e),
          statement = asText(o?.statement);
        return statement ? [{ kind: asText(o?.kind), statement }] : [];
      })
    : [];
  const methodology = asText(payload.investmentMethodology);
  const hasStructured = Boolean(
    question ||
    summaryItems.length ||
    holdings.length ||
    evidence.length ||
    memory.length ||
    methodology,
  );
  type HRow = (typeof holdings)[number];
  const cols = (
    [
      [
        "currentQuantity",
        "数量",
        (r: HRow) =>
          r.currentQuantity != null
            ? `${Fmt.formatNumber(r.currentQuantity, 4)}${r.quantityUnit ? ` ${r.quantityUnit}` : ""}`
            : "—",
      ],
      [
        "costBasis",
        "成本",
        (r: HRow) =>
          r.costBasis != null ? (
            <Money>{Fmt.formatAmount(r.costBasis, r.currency)}</Money>
          ) : (
            "—"
          ),
      ],
      [
        "marketValue",
        "市值",
        (r: HRow) =>
          r.marketValue != null ? (
            <Money>{Fmt.formatAmount(r.marketValue, r.currency)}</Money>
          ) : (
            "—"
          ),
      ],
      [
        "unrealizedProfit",
        "浮动盈亏",
        (r: HRow) =>
          r.unrealizedProfit != null ? (
            <Money>
              {Fmt.formatSigned(r.unrealizedProfit, (v) =>
                Fmt.formatAmount(v, r.currency),
              )}
            </Money>
          ) : (
            "—"
          ),
      ],
      [
        "weightPct",
        "仓位",
        (r: HRow) =>
          r.weightPct != null ? `${Fmt.formatNumber(r.weightPct, 2)}%` : "—",
      ],
    ] as const
  ).filter(([k]) => holdings.some((r) => r[k] != null));
  const scopeBadges = preview.groups.filter(
    (g) =>
      g.key !== "question" &&
      g.key !== "investmentMethodology" &&
      (g.included || g.key === "profile" || g.key === "holdings"),
  );
  return (
    <div className="context-preview-view">
      <div className="context-preview-meta">
        <DataStamp date={preview.generatedAt} source={preview.model} />
        <p className="muted">
          {previousQuestionCount
            ? `承接 ${previousQuestionCount} 条历史问题与上轮摘要`
            : "新对话"}
        </p>
        {scopeBadges.length > 0 && (
          <div className="context-preview-tags" aria-label="本次包含的数据范围">
            {scopeBadges.map((g) => (
              <Badge key={g.key} tone={g.included ? "info" : "neutral"}>
                {g.included
                  ? g.key === "profile"
                    ? g.label
                    : `${g.label} ${g.recordCount}`
                  : `未选 ${g.label}`}
              </Badge>
            ))}
          </div>
        )}
      </div>
      {question && (
        <section className="preview-section">
          <h3>本轮问题</h3>
          <p className="preview-prose">{question}</p>
        </section>
      )}
      {(previousQuestion || earlierQuestions.length > 0) && (
        <section className="preview-section">
          <h3>承接的对话</h3>
          <ul className="preview-list">
            {earlierQuestions.map((x, i) => (
              <li key={`earlier-${i}`}>{x}</li>
            ))}
            {previousQuestion && <li>{previousQuestion}</li>}
          </ul>
        </section>
      )}
      {summaryItems.length > 0 && (
        <section className="preview-section">
          <h3>财务档案</h3>
          <dl className="preview-summary-grid">
            {summaryItems.map((it) => (
              <div key={it.label}>
                <dt>{it.label}</dt>
                <dd>
                  {it.money ? (
                    <Money className="num">{it.value}</Money>
                  ) : (
                    <span className="num">{it.value}</span>
                  )}
                </dd>
              </div>
            ))}
          </dl>
        </section>
      )}
      {holdings.length > 0 && (
        <section className="preview-section">
          <h3>当前持仓（{holdings.length}）</h3>
          <div className="table-scroll">
            <table className="preview-holdings-table">
              <thead>
                <tr>
                  <th>标的</th>
                  {cols.map(([, l]) => (
                    <th key={l} className="num">
                      {l}
                    </th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {holdings.map((row) => {
                  const pnl =
                    row.unrealizedProfit != null
                      ? Number(row.unrealizedProfit)
                      : 0;
                  const sub = [
                    row.symbol &&
                    !row.name.includes(row.symbol) &&
                    !row.symbol.startsWith("CASH-")
                      ? row.symbol
                      : "",
                    row.currency,
                    row.contract ?? "",
                  ]
                    .filter(Boolean)
                    .join(" · ");
                  return (
                    <tr key={row.id}>
                      <td>
                        <strong>{row.name}</strong>
                        {sub && <small>{sub}</small>}
                      </td>
                      {cols.map(([k, , render]) => (
                        <td
                          key={k}
                          className={`num ${k === "unrealizedProfit" ? (pnl > 0 ? "gain" : pnl < 0 ? "loss" : "") : ""}`}
                        >
                          {render(row)}
                        </td>
                      ))}
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        </section>
      )}
      {evidence.length > 0 && (
        <section className="preview-section">
          <h3>研究资料（{evidence.length}）</h3>
          <ul className="preview-evidence-list">
            {evidence.map((it) => {
              const meta = [it.assetName, it.asOfDate, it.publisher]
                .filter(Boolean)
                .join(" · ");
              return (
                <li key={it.id}>
                  <strong>{it.title || "参考资料"}</strong>
                  {meta && <small>{meta}</small>}
                  {it.claim && <p className="preview-prose">{it.claim}</p>}
                </li>
              );
            })}
          </ul>
        </section>
      )}
      {memory.length > 0 && (
        <section className="preview-section">
          <h3>长期记忆（{memory.length}）</h3>
          <ul className="preview-list">
            {memory.map((it, i) => (
              <li key={i}>
                {it.kind && <Badge>{memKind[it.kind] ?? it.kind}</Badge>}{" "}
                {it.statement}
              </li>
            ))}
          </ul>
        </section>
      )}
      {methodology && (
        <details className="preview-collapsible">
          <summary>投资方法论</summary>
          <p className="preview-prose">{methodology}</p>
        </details>
      )}
      {!hasStructured && (
        <section className="preview-section">
          <h3>发送内容</h3>
          <pre className="context-preview">
            {preview.renderedContext?.trim() ||
              JSON.stringify(preview.payload, null, 2)}
          </pre>
        </section>
      )}
    </div>
  );
}
