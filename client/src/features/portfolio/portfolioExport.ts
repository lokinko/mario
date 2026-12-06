import { localDateValue } from "../../lib/dates";
import * as F from "../../lib/format";
import type { AccountingHolding, Holding, Snapshot } from "../../types/user";
import * as M from "./holdingMetrics";
export const {
  multiplyDecimalStrings,
  subtractDecimalStrings,
  sumDecimalStrings,
} = M;
export type PortfolioExportFormat = "pdf" | "csv" | "markdown";
export type PortfolioExportReport = ReturnType<
  typeof buildPortfolioExportReport
>;
export type ReportCol = [string, number, boolean?];
export type ReportCell = [string, string?, string?];
export type ReportTable = {
  title: string;
  barL: string;
  barR: string;
  cols: ReportCol[];
  rows: ReportCell[][];
};
const DEC_RE = /^-?\d+(?:\.\d+)?$/;
const REF_STATUSES = ["unconfirmed", "provisional", "corporate_pending_price"];
const zm = () => ({ value: null as string | null, missing: 0 });
const zeroAcc = () => ({
  value: zm(),
  cost: zm(),
  unrealized: zm(),
  realized: zm(),
});
const pct = (part: string | null, total: string | null) => {
  const t = Number(total),
    p = Number(part);
  return part != null && total != null && t > 0 && Number.isFinite(p)
    ? F.formatNumber((p / t) * 100, 2, true) + "%"
    : null;
};
const resolveFx = (h: Holding, base: string, ex?: AccountingHolding) =>
  h.currency === base
    ? "1"
    : ex?.fxRate && DEC_RE.test(ex.fxRate) && Number(ex.fxRate) > 0
      ? ex.fxRate
      : h.fxRateToBase != null &&
          Number.isFinite(h.fxRateToBase) &&
          h.fxRateToBase > 0
        ? String(h.fxRateToBase)
        : null;
const toBase = (
  v: string | null,
  c: string,
  base: string,
  fx: string | null,
) =>
  v == null
    ? null
    : c === base
      ? v
      : Number(v) === 0
        ? "0"
        : fx != null
          ? M.multiplyDecimalStrings(v, fx)
          : null;
const groupByCcy = <T extends { currency: string; baseValue: string | null }>(
  items: T[],
  base: string,
  nativeOf: (x: T) => string | null,
) =>
  [...new Set(items.map((x) => x.currency))]
    .sort((a, b) => (a === base ? -1 : b === base ? 1 : a.localeCompare(b)))
    .map((currency) => {
      const list = items.filter((x) => x.currency === currency),
        natives = list.map(nativeOf).filter((v): v is string => v != null),
        missingBaseCount = list.filter((x) => x.baseValue == null).length;
      return {
        currency,
        list,
        subtotalNative: natives.length ? M.sumDecimalStrings(natives) : null,
        subtotalBase:
          !missingBaseCount && list.length
            ? M.sumDecimalStrings(list.map((x) => x.baseValue!))
            : null,
        missingBaseCount,
      };
    });
export function buildPortfolioExportReport(
  snapshot: Snapshot,
  options: { includeClosed?: boolean; now?: Date } = {},
) {
  const includeClosed = options.includeClosed ?? false,
    now = options.now ?? new Date(),
    exportDate = localDateValue(now),
    exportedAt = `${exportDate} ${String(now.getHours()).padStart(2, "0")}:${String(now.getMinutes()).padStart(2, "0")}`,
    base = snapshot.profile.baseCurrency,
    comparable = snapshot.valuationStatus.comparable,
    displayAcc = M.mergeOptionAccounting(snapshot),
    valuationDate =
      snapshot.valuationStatus.alignedValuationDate ??
      snapshot.valuationStatus.valuationDates[0] ??
      null,
    totalAssets = comparable
      ? (snapshot.accounting?.totalValue ?? String(snapshot.totalValue))
      : null,
    rawLiab = (
      snapshot.profile.exactAmounts?.liabilities ??
      String(snapshot.profile.liabilities ?? 0)
    ).trim(),
    hasLiab =
      snapshot.profile.providedFields == null ||
      snapshot.profile.providedFields.includes("liabilities"),
    liabilities =
      hasLiab && DEC_RE.test(rawLiab) && Number(rawLiab) > 0 ? rawLiab : null,
    netAssets =
      totalAssets != null && liabilities != null
        ? M.subtractDecimalStrings(totalAssets, liabilities)
        : null,
    invAcc = snapshot.accounting?.investments ?? zeroAcc(),
    cashAcc = snapshot.accounting?.cash ?? zeroAcc(),
    allInv = M.sortInvestmentHoldings(
      snapshot.holdings.filter(
        (h) => h.assetClass !== "现金" && !snapshot.optionContracts?.[h.id],
      ),
      snapshot,
      "value-desc",
    ),
    isClosed = (h: Holding) =>
      M.isClosedHolding(
        h,
        Boolean(
          snapshot.holdingTradeSummaries?.[h.id] ||
          snapshot.stockOptionTotals?.[h.id],
        ),
      ) && !snapshot.stockOptionTotals?.[h.id]?.openContracts,
    closedHoldingCount = allInv.filter(isClosed).length,
    fxMap = new Map<
      string,
      {
        currency: string;
        rate: string | null;
        observedOn: string;
        source: string;
      }
    >(),
    regFx = (h: Holding, rate: string | null) => {
      if (h.currency !== base && !fxMap.get(h.currency)?.rate)
        fxMap.set(h.currency, {
          currency: h.currency,
          rate,
          observedOn: h.fxRateObservedOn || "",
          source: h.fxRateSource || "",
        });
    };
  const holdingRows = (
    includeClosed ? allInv : allInv.filter((h) => !isClosed(h))
  ).map((h) => {
    const ex = displayAcc[h.id],
      usable = ex?.usable !== false,
      closed = isClosed(h),
      hasOptions = Boolean(snapshot.stockOptionTotals?.[h.id]),
      ts = snapshot.holdingTradeSummaries?.[h.id],
      val = snapshot.holdingValuations?.find((v) => v.holdingId === h.id),
      mv = usable ? (ex?.marketValue ?? String(h.marketValue)) : null,
      cb = usable ? (ex?.costBasis ?? String(h.costBasis)) : null,
      up = usable
        ? (ex?.unrealizedProfit ??
          (closed
            ? "0"
            : h.costBasis > 0
              ? String(h.marketValue - h.costBasis)
              : null))
        : null,
      fx = resolveFx(h, base, ex),
      bv = usable ? toBase(mv, h.currency, base, fx) : null;
    regFx(h, fx);
    const optNum = (a?: string | null, b?: number | null) =>
      usable ? (a ?? (b != null ? String(b) : null)) : null;
    return {
      id: h.id,
      name: h.name,
      symbol: h.symbol,
      assetClass: h.assetClass,
      currency: h.currency,
      account: ts?.account || "",
      closed,
      usable,
      hasOptions,
      quantity: optNum(ex?.quantity, h.quantity),
      currentPrice: optNum(ex?.currentPrice, h.currentPrice),
      costPrice: optNum(ex?.costPrice, h.costPrice),
      marketValue: mv,
      costBasis: cb,
      fxRate: fx,
      baseValue: bv,
      weightPct: !closed ? pct(bv, totalAssets) : null,
      unrealizedProfit: up,
      unrealizedPct:
        !hasOptions && up != null && cb != null && Number(cb) > 0
          ? F.formatPercent((Number(up) / Number(cb)) * 100)
          : null,
      settledProfit: usable
        ? (ex?.settledProfit ?? ts?.settledProfit ?? null)
        : null,
      valuationDate: val?.observedOn || h.valuationDate || "",
      notes: [
        hasOptions && "含关联期权",
        ex?.priceStatus && REF_STATUSES.includes(ex.priceStatus) && "参考价",
        !usable && "待核对",
        usable &&
          h.currency !== base &&
          bv == null &&
          mv != null &&
          Number(mv) !== 0 &&
          "缺少汇率",
        closed && "已清仓",
      ].filter(Boolean) as string[],
    };
  });
  const holdingGroups = groupByCcy(holdingRows, base, (r) => r.marketValue).map(
    ({ list, ...g }) => ({ ...g, holdings: list }),
  );
  const optionsRows = Object.entries(snapshot.optionContracts ?? {}).flatMap(
    ([id, c]) => {
      const h = snapshot.holdings.find((x) => x.id === id);
      if (!h) return [];
      const u = snapshot.holdings.find((x) => x.id === c.underlyingId),
        ex = snapshot.accounting?.holdings[id],
        usable = ex?.usable !== false,
        quantity =
          snapshot.holdingTradeSummaries?.[id]?.quantity ??
          (h.quantity != null ? String(h.quantity) : "0"),
        closed = Number(quantity) === 0;
      if (!includeClosed && closed) return [];
      return [
        {
          id,
          underlyingId: c.underlyingId,
          underlyingName: u?.name ?? c.underlyingId,
          underlyingSymbol: u?.symbol ?? "",
          name: h.name,
          currency: h.currency,
          account: c.account,
          optionType: c.optionType,
          side: c.side,
          strike: c.strike,
          expiresOn: c.expiresOn,
          multiplier: c.multiplier,
          quantity,
          marketValue: usable
            ? (ex?.marketValue ?? String(h.marketValue))
            : null,
          unrealizedProfit: usable ? (ex?.unrealizedProfit ?? null) : null,
          settledProfit: usable ? (ex?.settledProfit ?? null) : null,
          usable,
          closed,
          notes: [
            ex?.priceStatus &&
              REF_STATUSES.includes(ex.priceStatus) &&
              "参考价",
            !usable && "待核对",
            closed && "已平仓",
          ].filter(Boolean) as string[],
        },
      ];
    },
  );
  const cashHoldings = snapshot.holdings.filter((h) => h.assetClass === "现金"),
    cashAmt = (h: Holding) =>
      snapshot.cashBalances?.find((b) => b.holdingId === h.id)?.amount ??
      snapshot.accounting?.holdings[h.id]?.marketValue ??
      String(h.marketValue),
    cashRows = [...cashHoldings]
      .sort(
        (a, b) =>
          Number(cashAmt(b)) - Number(cashAmt(a)) ||
          a.name.localeCompare(b.name, "zh-CN"),
      )
      .map((h) => {
        const amount = cashAmt(h),
          bal = snapshot.cashBalances?.find((b) => b.holdingId === h.id),
          fx = resolveFx(h, base, snapshot.accounting?.holdings[h.id]),
          bv = toBase(amount, h.currency, base, fx),
          rec = Boolean(bal?.needsReconciliation);
        regFx(h, fx);
        return {
          id: h.id,
          name: h.name,
          currency: h.currency,
          amount,
          fxRate: fx,
          baseValue: bv,
          weightPct: pct(bv, totalAssets),
          confirmedOn: bal?.confirmedOn || h.valuationDate || "",
          needsReconciliation: rec,
          notes: [
            rec && "待核对",
            h.currency !== base &&
              bv == null &&
              Number(amount) !== 0 &&
              "缺少汇率",
          ].filter(Boolean) as string[],
        };
      }),
    cashGroups = groupByCcy(cashRows, base, (a) => a.amount).map(
      ({ list, subtotalNative, ...g }) => ({
        ...g,
        accounts: list,
        subtotalNative: subtotalNative ?? "0",
      }),
    );
  return {
    summary: {
      exportDate,
      exportedAt,
      baseCurrency: base,
      comparable,
      valuationDate,
      totalAssets,
      liabilities,
      netAssets,
      investments: {
        value: invAcc.value,
        cost: invAcc.cost,
        unrealized: invAcc.unrealized,
        realized: invAcc.realized,
      },
      cash: { value: cashAcc.value },
      investmentPct: pct(invAcc.value.value, totalAssets),
      cashPct: pct(cashAcc.value.value, totalAssets),
      openHoldingCount: allInv.length - closedHoldingCount,
      closedHoldingCount,
      optionCount: optionsRows.length,
      cashAccountCount: cashHoldings.length,
    },
    holdingGroups,
    options: optionsRows,
    cashGroups,
    fxRates: [...fxMap.values()].sort((a, b) =>
      a.currency.localeCompare(b.currency),
    ),
    issues: snapshot.valuationStatus.issues.map((i) => ({
      code: i.code,
      target:
        i.holdingIds
          .map((id) => snapshot.holdings.find((h) => h.id === id)?.name)
          .filter(Boolean)
          .join("、") ||
        i.currency ||
        "组合数据",
      message: i.message,
    })),
    totalItemCount:
      holdingRows.length + optionsRows.length + cashHoldings.length,
  };
}
export const portfolioExportFilename = (
  r: PortfolioExportReport,
  f: PortfolioExportFormat,
) => `mario-资产清单-${r.summary.exportDate}.${f === "markdown" ? "md" : f}`;
export const moneyDash = (v: string | null, c: string) =>
  v == null ? "—" : F.formatMoney(v, c);
export const signedDash = (v: string | null, c: string) =>
  v == null ? "—" : F.formatSigned(v, (x) => F.formatMoney(x, c));
export const signedAmtDash = (v: string | null, c: string) =>
  v == null ? "—" : F.formatSigned(v, (x) => F.formatAmount(x, c));
const optTag = (o: PortfolioExportReport["options"][number], sep = " ") =>
  `${o.optionType === "call" ? "认购" : "认沽"}${sep}${o.side === "long" ? "多头" : "空头"}`;
const csvCell = (v: string) =>
  /[",\r\n]/.test(v) ? `"${v.replace(/"/g, '""')}"` : v;
const mdCell = (v: string) => v.replace(/\|/g, "\\|").replace(/\r?\n/g, " ");
const mdTable = (h: string[], body: string[][]) =>
  [
    `| ${h.map(mdCell).join(" | ")} |`,
    `| ${h.map(() => "---").join(" | ")} |`,
    ...body.map((r) => `| ${r.map(mdCell).join(" | ")} |`),
  ].join("\n");
const escHtml = (v: string) =>
  v.replace(
    /[&<>"']/g,
    (m) =>
      ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[
        m
      ]!,
  );
const csvRow = (
  kind: string,
  currency: string,
  name: string,
  rest: Record<number, string | null | undefined>,
) =>
  Array.from({ length: 18 }, (_, i) =>
    i === 0 ? kind : i === 1 ? currency : i === 2 ? name : (rest[i] ?? ""),
  );
const missTxt = (n: number) => (n > 0 ? `待补 ${n} 项` : "");
export function buildReportSections(
  report: PortfolioExportReport,
  pnl: (v: string | null) => string | undefined,
): { heading: string; empty?: string; tables: ReportTable[] }[] {
  const base = report.summary.baseCurrency;
  const hCols: ReportCol[] = [
    ["资产", 185],
    ["数量", 72, true],
    ["现价/成本", 92, true],
    ["原币市值", 92, true],
    [`折合 ${base}`, 92, true],
    ["浮动盈亏", 92, true],
    ["已结算收益", 85, true],
  ];
  return [
    {
      heading: "投资持仓明细",
      empty: "暂无持仓",
      tables: report.holdingGroups.map((g) => ({
        title: "投资持仓明细",
        barL: `${g.currency} 持仓（${g.holdings.length} 项）`,
        barR: `原币：${moneyDash(g.subtotalNative, g.currency)} · 折合 ${base}：${g.subtotalBase == null ? "待补" : F.formatMoney(g.subtotalBase, base)}`,
        cols: hCols,
        rows: g.holdings.map((r): ReportCell[] => [
          [
            r.name,
            [r.symbol, r.assetClass, ...r.notes].filter(Boolean).join(" · "),
          ],
          [r.quantity == null ? "—" : F.formatNumber(r.quantity, 4)],
          [
            r.currentPrice == null
              ? "—"
              : F.formatNumber(r.currentPrice, 2, true),
            r.costPrice == null
              ? undefined
              : `成本 ${F.formatNumber(r.costPrice, 2, true)}`,
          ],
          [
            r.marketValue == null
              ? "—"
              : F.formatAmount(r.marketValue, r.currency),
          ],
          [
            r.baseValue == null ? "—" : F.formatAmount(r.baseValue, base),
            r.weightPct ?? undefined,
          ],
          [
            signedAmtDash(r.unrealizedProfit, r.currency),
            r.unrealizedPct ?? undefined,
            pnl(r.unrealizedProfit),
          ],
          [
            signedAmtDash(r.settledProfit, r.currency),
            undefined,
            pnl(r.settledProfit),
          ],
        ]),
      })),
    },
    ...(report.options.length
      ? [
          {
            heading: `关联期权合约明细（${report.options.length} 项，净值已合并至标的持仓）`,
            tables: [
              {
                title: "期权合约",
                barL: "期权合约",
                barR: "",
                cols: [
                  ["标的与合约", 240],
                  ["账户", 90],
                  ["张数", 60, true],
                  ["净市值", 110, true],
                  ["浮动盈亏", 105, true],
                  ["已结算盈亏", 105, true],
                ] as ReportCol[],
                rows: report.options.map((o): ReportCell[] => [
                  [
                    `${o.underlyingName} · ${o.strike} ${optTag(o)}`,
                    `到期 ${o.expiresOn} · 乘数 ${o.multiplier}`,
                  ],
                  [o.account || "—"],
                  [o.quantity],
                  [moneyDash(o.marketValue, o.currency)],
                  [
                    signedDash(o.unrealizedProfit, o.currency),
                    undefined,
                    pnl(o.unrealizedProfit),
                  ],
                  [
                    signedDash(o.settledProfit, o.currency),
                    undefined,
                    pnl(o.settledProfit),
                  ],
                ]),
              },
            ],
          },
        ]
      : []),
    {
      heading: "现金与存款账户",
      empty: "暂无存款",
      tables: report.cashGroups.map((g) => ({
        title: "现金与存款账户",
        barL: `${g.currency} 存款账户（${g.accounts.length} 个）`,
        barR: `原币：${F.formatMoney(g.subtotalNative, g.currency)} · 折合 ${base}：${g.subtotalBase == null ? "待补汇率" : F.formatMoney(g.subtotalBase, base)}`,
        cols: [
          ["账户名称", 230],
          ["币种", 70],
          ["账户余额", 140, true],
          [`折合 ${base}`, 150, true],
          ["核对日期", 120, true],
        ] as ReportCol[],
        rows: g.accounts.map((a): ReportCell[] => [
          [a.name, a.notes.join(" · ") || undefined],
          [a.currency],
          [F.formatAmount(a.amount, a.currency)],
          [
            a.baseValue == null ? "—" : F.formatAmount(a.baseValue, base),
            a.weightPct ?? undefined,
          ],
          [a.confirmedOn || "—"],
        ]),
      })),
    },
  ];
}
export function formatPortfolioCsv(report: PortfolioExportReport): string {
  const { summary: s } = report,
    base = s.baseCurrency;
  const rows: string[][] = [
    `分类,币种,名称,代码,类别/类型,账户,数量,现价,成本价,原币金额,汇率,折合记账币种(${base}),占比,浮动盈亏,浮动盈亏率,已结算收益,估值/核对日期,状态说明`.split(
      ",",
    ),
    ...report.holdingGroups.flatMap((g) =>
      g.holdings.map((r) => [
        "投资持仓",
        r.currency,
        r.name,
        r.symbol,
        r.assetClass,
        r.account,
        r.quantity ?? "",
        r.currentPrice ?? "",
        r.costPrice ?? "",
        r.marketValue ?? "",
        r.fxRate ?? "",
        r.baseValue ?? "",
        r.weightPct ?? "",
        r.unrealizedProfit ?? "",
        r.unrealizedPct ?? "",
        r.settledProfit ?? "",
        r.valuationDate,
        r.notes.join("；"),
      ]),
    ),
    ...report.options.map((o) =>
      csvRow("关联期权", o.currency, o.name, {
        3: o.underlyingSymbol,
        4: optTag(o, "/"),
        5: o.account,
        6: o.quantity,
        8: o.strike,
        9: o.marketValue,
        13: o.unrealizedProfit,
        15: o.settledProfit,
        16: o.expiresOn,
        17: ["已合并计入标的持仓", ...o.notes].join("；"),
      }),
    ),
    ...report.cashGroups.flatMap((g) =>
      g.accounts.map((a) =>
        csvRow("现金与存款", a.currency, a.name, {
          4: "现金/存款",
          5: a.name,
          9: a.amount,
          10: a.fxRate,
          11: a.baseValue,
          12: a.weightPct,
          16: a.confirmedOn,
          17: a.notes.join("；"),
        }),
      ),
    ),
    csvRow("汇总", base, "持仓合计", {
      8: s.investments.cost.value,
      11: s.investments.value.value,
      12: s.investmentPct,
      13: s.investments.unrealized.value,
      15: s.investments.realized.value,
      16: s.valuationDate,
      17: missTxt(s.investments.value.missing),
    }),
    csvRow("汇总", base, "现金与存款合计", {
      11: s.cash.value.value,
      12: s.cashPct,
      17: missTxt(s.cash.value.missing),
    }),
    csvRow("汇总", base, "总资产", {
      11: s.totalAssets,
      12: s.totalAssets != null ? "100.00%" : "",
      16: s.valuationDate,
      17: s.comparable ? "" : "部分资产汇率或估值待核对",
    }),
    ...(s.liabilities != null
      ? [
          csvRow("汇总", base, "负债与净资产", {
            11: s.netAssets,
            17: `已扣负债 ${s.liabilities}`,
          }),
        ]
      : []),
  ];
  return (
    "\uFEFF" + rows.map((r) => r.map(csvCell).join(",")).join("\r\n") + "\r\n"
  );
}
export function formatPortfolioMarkdown(report: PortfolioExportReport): string {
  const { summary: s } = report,
    base = s.baseCurrency;
  const parts = [
    "# Mario 个人资产清单",
    "",
    `- 导出时间：${s.exportedAt}`,
    `- 记账币种：${base}`,
    `- 估值基准日：${s.valuationDate ?? "未完全对齐"}`,
    `- 覆盖范围：持仓 ${s.openHoldingCount} 项（已清仓 ${s.closedHoldingCount} 项）、期权 ${s.optionCount} 项、存款账户 ${s.cashAccountCount} 个`,
    "",
    "## 一、资产总览",
    "",
    mdTable(
      ["项目", `金额（${base}）`, "占总资产", "说明"],
      [
        [
          "总资产",
          moneyDash(s.totalAssets, base),
          s.totalAssets != null ? "100.00%" : "—",
          s.comparable ? "已对齐" : "存在待核对或缺少汇率项",
        ],
        [
          "投资持仓市值",
          moneyDash(s.investments.value.value, base),
          s.investmentPct ?? "—",
          missTxt(s.investments.value.missing),
        ],
        [
          "投资持仓成本",
          moneyDash(s.investments.cost.value, base),
          "—",
          missTxt(s.investments.cost.missing),
        ],
        ["浮动盈亏", signedDash(s.investments.unrealized.value, base), "—", ""],
        ["已结算收益", signedDash(s.investments.realized.value, base), "—", ""],
        [
          "现金与存款",
          moneyDash(s.cash.value.value, base),
          s.cashPct ?? "—",
          missTxt(s.cash.value.missing),
        ],
        ...(s.liabilities != null
          ? [
              ["负债", moneyDash(s.liabilities, base), "—", ""],
              ["净资产", moneyDash(s.netAssets, base), "—", ""],
            ]
          : []),
      ],
    ),
  ];
  if (report.issues.length)
    parts.push(
      "",
      "## 二、待核对与提醒事项",
      "",
      ...report.issues.map((i) => `- **${i.target}**：${i.message}`),
    );
  for (const sec of buildReportSections(report, () => undefined)) {
    parts.push("", `## ${sec.heading}`);
    if (!sec.tables.length) {
      parts.push("", sec.empty || "暂无数据。");
      continue;
    }
    for (const t of sec.tables)
      parts.push(
        "",
        `### ${t.barL}`,
        "",
        mdTable(
          t.cols.map(([h]) => h),
          t.rows.map((r) => r.map(([v, sub]) => (sub ? `${v}（${sub}）` : v))),
        ),
      );
  }
  if (report.fxRates.length)
    parts.push(
      "",
      "## 汇率参考",
      "",
      mdTable(
        ["币种", `至 ${base} 汇率`, "观测日期", "来源"],
        report.fxRates.map((f) => [
          f.currency,
          f.rate ?? "缺失",
          f.observedOn || "—",
          f.source || "—",
        ]),
      ),
    );
  return parts.join("\n") + "\n";
}
function formatPortfolioPrintHtml(
  report: PortfolioExportReport,
  pnlScheme: "cn" | "intl" = "cn",
): string {
  const { summary: s } = report,
    base = s.baseCurrency,
    [up, down] =
      pnlScheme === "intl" ? ["#2f7350", "#b4382f"] : ["#b4382f", "#2f7350"];
  const pnl = (v: string | null) =>
    !v || Number(v) === 0 ? undefined : Number(v) > 0 ? up : down;
  const secs = buildReportSections(report, pnl)
    .map(
      (sec) =>
        `<section><h2>${escHtml(sec.heading)}</h2>${sec.tables.length ? sec.tables.map((t) => `<div class="group"><div class="bar"><strong>${escHtml(t.barL)}</strong><span>${escHtml(t.barR)}</span></div><table><thead><tr>${t.cols.map(([l, , r]) => `<th${r ? ' class="n"' : ""}>${escHtml(l)}</th>`).join("")}</tr></thead><tbody>${t.rows.map((row) => `<tr>${row.map(([v, sub, c], i) => `<td${t.cols[i][2] ? ' class="n"' : ""}${c ? ` style="color:${c}"` : ""}>${i === 0 ? `<strong>${escHtml(v)}</strong>` : escHtml(v)}${sub ? `<div class="sub">${escHtml(sub)}</div>` : ""}</td>`).join("")}</tr>`).join("")}</tbody></table></div>`).join("") : `<p>${sec.empty}</p>`}</section>`,
    )
    .join("");
  const kpis = [
    ["持仓市值", moneyDash(s.investments.value.value, base)],
    ["现金与存款", moneyDash(s.cash.value.value, base)],
    [
      "浮动盈亏",
      signedDash(s.investments.unrealized.value, base),
      pnl(s.investments.unrealized.value),
    ],
    [
      "已结算收益",
      signedDash(s.investments.realized.value, base),
      pnl(s.investments.realized.value),
    ],
  ]
    .map(
      ([l, v, c]) =>
        `<div class="kpi"><div>${l}</div><strong${c ? ` style="color:${c}"` : ""}>${escHtml(v!)}</strong></div>`,
    )
    .join("");
  return `<!DOCTYPE html><html lang="zh-CN"><head><meta charset="utf-8"/><title>${escHtml(portfolioExportFilename(report, "pdf"))}</title><style>@page{size:A4;margin:14mm}*{box-sizing:border-box}body{margin:0;color:#16283b;font:12px/1.5 -apple-system,"PingFang SC",sans-serif}header{display:flex;justify-content:space-between;padding:16px 20px;border-radius:10px;background:#162d49;color:#f5f8fd;margin-bottom:14px}h1{margin:0 0 4px;font-size:20px}h2{font-size:14px;margin:14px 0 8px;border-left:3px solid #315bb1;padding-left:8px}.kpis{display:grid;grid-template-columns:repeat(4,1fr);gap:10px;margin-bottom:14px}.kpi{border:1px solid #dce4ee;border-radius:8px;padding:10px;background:#f8fafd}.bar{display:flex;justify-content:space-between;padding:6px 10px;background:#eef3f9;border:1px solid #dce4ee;border-bottom:0;font-size:11px}table{width:100%;border-collapse:collapse;margin-bottom:10px}th,td{border:1px solid #dce4ee;padding:6px 8px;text-align:left}th{background:#f5f8fc;font-size:11px}.n{text-align:right;font-variant-numeric:tabular-nums;white-space:nowrap}.sub{font-size:10px;color:#687a8d}.issues{border:1px solid #e6cfa3;background:#fdf8ee;padding:8px 12px;border-radius:6px;margin-bottom:12px}</style></head><body><header><div><h1>mario · 个人资产清单</h1><p>导出时间：${escHtml(s.exportedAt)} · 记账币种：${escHtml(base)} · 估值日期：${escHtml(s.valuationDate ?? "未对齐")}</p></div><div class="n"><div>总资产（${escHtml(base)}）</div><strong>${escHtml(moneyDash(s.totalAssets, base))}</strong>${s.liabilities != null ? `<div>净资产 ${escHtml(moneyDash(s.netAssets, base))} · 已扣负债 ${escHtml(moneyDash(s.liabilities, base))}</div>` : ""}</div></header><div class="kpis">${kpis}</div>${report.issues.length ? `<div class="issues"><strong>待核对提醒（${report.issues.length} 项）</strong><ul>${report.issues.map((i) => `<li>${escHtml(i.target)}：${escHtml(i.message)}</li>`).join("")}</ul></div>` : ""}${secs}${report.fxRates.length ? `<div class="sub">汇率参考（至 ${escHtml(base)}）：${report.fxRates.map((f) => `${escHtml(f.currency)}=${escHtml(f.rate ?? "缺失")}`).join(" ｜ ")}</div>` : ""}</body></html>`;
}
export function printPortfolioReport(report: PortfolioExportReport): void {
  const frame = document.createElement("iframe");
  frame.setAttribute("aria-hidden", "true");
  Object.assign(frame.style, {
    position: "fixed",
    right: "0",
    bottom: "0",
    width: "0",
    height: "0",
    border: "0",
  });
  document.body.appendChild(frame);
  const cleanup = () => window.setTimeout(() => frame.remove(), 1000);
  const win = frame.contentWindow;
  if (!win) {
    frame.remove();
    throw new Error("打印窗口不可用");
  }
  win.document.open();
  win.document.write(
    formatPortfolioPrintHtml(
      report,
      document.documentElement.dataset.pnl === "intl" ? "intl" : "cn",
    ),
  );
  win.document.close();
  win.focus();
  win.addEventListener("afterprint", cleanup, { once: true });
  win.print();
  cleanup();
}
