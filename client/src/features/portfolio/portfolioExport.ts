import { localDateValue } from "../../lib/dates";
import {
  formatAmount,
  formatMoney,
  formatNumber,
  formatPercent,
  formatSigned,
} from "../../lib/format";
import type {
  AccountingHolding,
  DataIssue,
  Holding,
  OptionContract,
  Snapshot,
} from "../../types/user";
import { isClosedHolding, sortInvestmentHoldings } from "./holdingMetrics";

const DECIMAL_PATTERN = /^-?\d+(?:\.\d+)?$/;

function parseDecimalParts(raw: string): {
  neg: boolean;
  whole: string;
  frac: string;
  valid: boolean;
} {
  const text = raw.trim();
  if (!DECIMAL_PATTERN.test(text)) {
    return { neg: false, whole: "0", frac: "", valid: false };
  }
  const neg = text.startsWith("-");
  const [whole, frac = ""] = text.replace(/^-/, "").split(".");
  return { neg, whole, frac, valid: true };
}

function formatScaledBigInt(value: bigint, scale: number): string {
  if (value === 0n) return "0";
  const neg = value < 0n;
  const abs = (neg ? -value : value).toString().padStart(scale + 1, "0");
  if (scale === 0) return (neg ? "-" : "") + abs;
  const intPart = abs.slice(0, -scale);
  const fracPart = abs.slice(-scale).replace(/0+$/, "");
  return (neg ? "-" : "") + intPart + (fracPart ? "." + fracPart : "");
}

export function sumDecimalStrings(values: string[]): string {
  let maxScale = 0;
  const parts = values.map((raw) => {
    const parsed = parseDecimalParts(raw);
    if (parsed.frac.length > maxScale) maxScale = parsed.frac.length;
    return parsed;
  });
  const factor = 10n ** BigInt(maxScale);
  let total = 0n;
  for (const { neg, whole, frac } of parts) {
    const units =
      BigInt(whole) * factor + BigInt(frac.padEnd(maxScale, "0") || "0");
    total += neg ? -units : units;
  }
  return formatScaledBigInt(total, maxScale);
}

export function multiplyDecimalStrings(a: string, b: string): string {
  const left = parseDecimalParts(a);
  const right = parseDecimalParts(b);
  if (!left.valid || !right.valid) return "0";
  const scale = left.frac.length + right.frac.length;
  const leftInt = BigInt(left.whole + left.frac);
  const rightInt = BigInt(right.whole + right.frac);
  const sign = left.neg !== right.neg ? -1n : 1n;
  return formatScaledBigInt(sign * leftInt * rightInt, scale);
}

export function subtractDecimalStrings(a: string, b: string): string {
  const left = parseDecimalParts(a);
  const right = parseDecimalParts(b);
  if (!left.valid && !right.valid) return "0";
  const scale = Math.max(left.frac.length, right.frac.length);
  const factor = 10n ** BigInt(scale);
  const leftUnits =
    (BigInt(left.whole) * factor +
      BigInt(left.frac.padEnd(scale, "0") || "0")) *
    (left.neg ? -1n : 1n);
  const rightUnits =
    (BigInt(right.whole) * factor +
      BigInt(right.frac.padEnd(scale, "0") || "0")) *
    (right.neg ? -1n : 1n);
  return formatScaledBigInt(leftUnits - rightUnits, scale);
}

export type PortfolioExportFormat = "pdf" | "csv" | "markdown";

export type PortfolioExportOptions = {
  includeClosed?: boolean;
  now?: Date;
};

export interface ExportSummaryMetric {
  value: string | null;
  missing: number;
}

export interface ExportSummary {
  exportDate: string;
  exportedAt: string;
  baseCurrency: string;
  comparable: boolean;
  valuationDate: string | null;
  totalAssets: string | null;
  liabilities: string | null;
  netAssets: string | null;
  investments: {
    value: ExportSummaryMetric;
    cost: ExportSummaryMetric;
    unrealized: ExportSummaryMetric;
    realized: ExportSummaryMetric;
  };
  cash: {
    value: ExportSummaryMetric;
  };
  investmentPct: string | null;
  cashPct: string | null;
  openHoldingCount: number;
  closedHoldingCount: number;
  optionCount: number;
  cashAccountCount: number;
}

export interface ExportHoldingRow {
  id: string;
  name: string;
  symbol: string;
  assetClass: Holding["assetClass"];
  currency: string;
  account: string;
  closed: boolean;
  usable: boolean;
  hasOptions: boolean;
  quantity: string | null;
  currentPrice: string | null;
  costPrice: string | null;
  marketValue: string | null;
  costBasis: string | null;
  fxRate: string | null;
  baseValue: string | null;
  weightPct: string | null;
  unrealizedProfit: string | null;
  unrealizedPct: string | null;
  settledProfit: string | null;
  valuationDate: string;
  notes: string[];
}

export interface ExportHoldingGroup {
  currency: string;
  holdings: ExportHoldingRow[];
  subtotalNative: string | null;
  subtotalBase: string | null;
  missingBaseCount: number;
}

export interface ExportOptionRow {
  id: string;
  underlyingId: string;
  underlyingName: string;
  underlyingSymbol: string;
  name: string;
  currency: string;
  account: string;
  optionType: OptionContract["optionType"];
  side: OptionContract["side"];
  strike: string;
  expiresOn: string;
  multiplier: string;
  quantity: string;
  marketValue: string | null;
  unrealizedProfit: string | null;
  settledProfit: string | null;
  usable: boolean;
  closed: boolean;
  notes: string[];
}

export interface ExportCashRow {
  id: string;
  name: string;
  currency: string;
  amount: string;
  fxRate: string | null;
  baseValue: string | null;
  weightPct: string | null;
  confirmedOn: string;
  needsReconciliation: boolean;
  notes: string[];
}

export interface ExportCashGroup {
  currency: string;
  accounts: ExportCashRow[];
  subtotalNative: string;
  subtotalBase: string | null;
  missingBaseCount: number;
}

export interface ExportFxRateRow {
  currency: string;
  rate: string | null;
  observedOn: string;
  source: string;
}

export interface ExportIssueItem {
  code: DataIssue["code"];
  target: string;
  message: string;
}

export interface PortfolioExportReport {
  summary: ExportSummary;
  holdingGroups: ExportHoldingGroup[];
  options: ExportOptionRow[];
  cashGroups: ExportCashGroup[];
  fxRates: ExportFxRateRow[];
  issues: ExportIssueItem[];
  totalItemCount: number;
}

function localTimestamp(date: Date): {
  exportDate: string;
  exportedAt: string;
} {
  const exportDate = localDateValue(date);
  const hours = String(date.getHours()).padStart(2, "0");
  const minutes = String(date.getMinutes()).padStart(2, "0");
  return { exportDate, exportedAt: `${exportDate} ${hours}:${minutes}` };
}

function mergeStockOptionAccounting(
  snapshot: Snapshot,
): Record<string, AccountingHolding> {
  const merged: Record<string, AccountingHolding> = {
    ...(snapshot.accounting?.holdings ?? {}),
  };
  for (const [id, totals] of Object.entries(snapshot.stockOptionTotals ?? {})) {
    const existing = merged[id];
    if (!existing) continue;
    const hasProvisionalOption = Object.entries(
      snapshot.optionContracts ?? {},
    ).some(
      ([child, contract]) =>
        contract.underlyingId === id &&
        ["provisional", "unconfirmed"].includes(
          snapshot.accounting?.holdings[child]?.priceStatus ?? "",
        ),
    );
    merged[id] = {
      ...existing,
      priceStatus: hasProvisionalOption ? "provisional" : existing.priceStatus,
      marketValue: totals.marketValue,
      costBasis: totals.costBasis,
      unrealizedProfit: totals.unrealizedProfit,
      settledProfit: totals.settledProfit,
      usable: totals.usable,
    };
  }
  return merged;
}

function resolveFxRate(
  holding: Holding,
  baseCurrency: string,
  exact?: AccountingHolding,
): string | null {
  if (holding.currency === baseCurrency) return "1";
  if (
    exact?.fxRate &&
    DECIMAL_PATTERN.test(exact.fxRate) &&
    Number(exact.fxRate) > 0
  ) {
    return exact.fxRate;
  }
  if (
    holding.fxRateToBase != null &&
    Number.isFinite(holding.fxRateToBase) &&
    holding.fxRateToBase > 0
  ) {
    return String(holding.fxRateToBase);
  }
  return null;
}

function computeWeightPct(
  baseValue: string | null,
  totalAssets: string | null,
): string | null {
  if (baseValue == null || totalAssets == null) return null;
  const totalNum = Number(totalAssets);
  const partNum = Number(baseValue);
  if (
    !Number.isFinite(totalNum) ||
    totalNum <= 0 ||
    !Number.isFinite(partNum)
  ) {
    return null;
  }
  return formatNumber((partNum / totalNum) * 100, 2, true) + "%";
}

function emptyMetric(): ExportSummaryMetric {
  return { value: null, missing: 0 };
}

export function buildPortfolioExportReport(
  snapshot: Snapshot,
  options: PortfolioExportOptions = {},
): PortfolioExportReport {
  const includeClosed = options.includeClosed ?? false;
  const now = options.now ?? new Date();
  const { exportDate, exportedAt } = localTimestamp(now);
  const baseCurrency = snapshot.profile.baseCurrency;
  const comparable = snapshot.valuationStatus.comparable;
  const displayAccounting = mergeStockOptionAccounting(snapshot);

  const valuationDate =
    snapshot.valuationStatus.alignedValuationDate ??
    snapshot.valuationStatus.valuationDates[0] ??
    null;

  const totalAssets = !comparable
    ? null
    : (snapshot.accounting?.totalValue ?? String(snapshot.totalValue));

  const hasLiabilitiesField =
    snapshot.profile.providedFields == null ||
    snapshot.profile.providedFields.includes("liabilities");
  const rawLiabilities =
    snapshot.profile.exactAmounts?.liabilities ??
    String(snapshot.profile.liabilities ?? 0);
  const liabilities =
    hasLiabilitiesField &&
    DECIMAL_PATTERN.test(rawLiabilities.trim()) &&
    Number(rawLiabilities) > 0
      ? rawLiabilities.trim()
      : null;
  const netAssets =
    totalAssets != null && liabilities != null
      ? subtractDecimalStrings(totalAssets, liabilities)
      : null;

  const investmentsAccounting = snapshot.accounting?.investments ?? {
    value: emptyMetric(),
    cost: emptyMetric(),
    unrealized: emptyMetric(),
    realized: emptyMetric(),
  };
  const cashAccounting = snapshot.accounting?.cash ?? {
    value: emptyMetric(),
    cost: emptyMetric(),
    unrealized: emptyMetric(),
    realized: emptyMetric(),
  };

  const totalAssetsNum = totalAssets != null ? Number(totalAssets) : NaN;
  const calcRatio = (value: string | null): string | null => {
    if (
      value == null ||
      !Number.isFinite(totalAssetsNum) ||
      totalAssetsNum <= 0
    ) {
      return null;
    }
    return formatNumber((Number(value) / totalAssetsNum) * 100, 2, true) + "%";
  };

  const allInvestments = sortInvestmentHoldings(
    snapshot.holdings.filter(
      (item) =>
        item.assetClass !== "现金" && !snapshot.optionContracts?.[item.id],
    ),
    snapshot,
    "value-desc",
  );

  const isClosed = (item: Holding) =>
    isClosedHolding(
      item,
      Boolean(
        snapshot.holdingTradeSummaries?.[item.id] ||
        snapshot.stockOptionTotals?.[item.id],
      ),
    ) && !snapshot.stockOptionTotals?.[item.id]?.openContracts;

  const closedHoldingCount = allInvestments.filter(isClosed).length;
  const openHoldingCount = allInvestments.length - closedHoldingCount;
  const selectedInvestments = includeClosed
    ? allInvestments
    : allInvestments.filter((item) => !isClosed(item));

  const fxMap = new Map<string, ExportFxRateRow>();
  const registerFx = (holding: Holding, rate: string | null) => {
    if (holding.currency === baseCurrency) return;
    const prev = fxMap.get(holding.currency);
    const next: ExportFxRateRow = {
      currency: holding.currency,
      rate,
      observedOn: holding.fxRateObservedOn || "",
      source: holding.fxRateSource || "",
    };
    if (!prev || (!prev.rate && next.rate)) {
      fxMap.set(holding.currency, next);
    }
  };

  const holdingRows: ExportHoldingRow[] = selectedInvestments.map((item) => {
    const exact = displayAccounting[item.id];
    const usable = exact?.usable !== false;
    const closed = isClosed(item);
    const hasOptions = Boolean(snapshot.stockOptionTotals?.[item.id]);
    const tradeSummary = snapshot.holdingTradeSummaries?.[item.id];
    const valuation = snapshot.holdingValuations?.find(
      (v) => v.holdingId === item.id,
    );

    const quantity = usable
      ? (exact?.quantity ??
        (item.quantity != null ? String(item.quantity) : null))
      : null;
    const currentPrice = usable
      ? (exact?.currentPrice ??
        (item.currentPrice != null ? String(item.currentPrice) : null))
      : null;
    const costPrice = usable
      ? (exact?.costPrice ??
        (item.costPrice != null ? String(item.costPrice) : null))
      : null;
    const marketValue = usable
      ? (exact?.marketValue ?? String(item.marketValue))
      : null;
    const costBasis = usable
      ? (exact?.costBasis ?? String(item.costBasis))
      : null;
    const unrealizedProfit = usable
      ? (exact?.unrealizedProfit ??
        (closed
          ? "0"
          : item.costBasis > 0
            ? String(item.marketValue - item.costBasis)
            : null))
      : null;
    const settledProfit = usable
      ? (exact?.settledProfit ?? tradeSummary?.settledProfit ?? null)
      : null;

    const fxRate = resolveFxRate(item, baseCurrency, exact);
    registerFx(item, fxRate);

    let baseValue: string | null = null;
    if (usable && marketValue != null) {
      if (item.currency === baseCurrency) {
        baseValue = marketValue;
      } else if (Number(marketValue) === 0) {
        baseValue = "0";
      } else if (fxRate != null) {
        baseValue = multiplyDecimalStrings(marketValue, fxRate);
      }
    }

    const weightPct = !closed ? computeWeightPct(baseValue, totalAssets) : null;

    const unrealizedPct =
      !hasOptions &&
      unrealizedProfit != null &&
      costBasis != null &&
      Number(costBasis) > 0
        ? formatPercent((Number(unrealizedProfit) / Number(costBasis)) * 100)
        : null;

    const notes: string[] = [];
    if (hasOptions) notes.push("含关联期权");
    if (
      exact?.priceStatus &&
      ["unconfirmed", "provisional", "corporate_pending_price"].includes(
        exact.priceStatus,
      )
    ) {
      notes.push("参考价");
    }
    if (!usable) {
      notes.push("待核对");
    } else if (
      item.currency !== baseCurrency &&
      baseValue == null &&
      marketValue != null &&
      Number(marketValue) !== 0
    ) {
      notes.push("缺少汇率");
    }
    if (closed) notes.push("已清仓");

    return {
      id: item.id,
      name: item.name,
      symbol: item.symbol,
      assetClass: item.assetClass,
      currency: item.currency,
      account: tradeSummary?.account || "",
      closed,
      usable,
      hasOptions,
      quantity,
      currentPrice,
      costPrice,
      marketValue,
      costBasis,
      fxRate,
      baseValue,
      weightPct,
      unrealizedProfit,
      unrealizedPct,
      settledProfit,
      valuationDate: valuation?.observedOn || item.valuationDate || "",
      notes,
    };
  });

  const holdingCurrencyOrder = Array.from(
    new Set(holdingRows.map((row) => row.currency)),
  ).sort((a, b) =>
    a === baseCurrency ? -1 : b === baseCurrency ? 1 : a.localeCompare(b),
  );

  const holdingGroups: ExportHoldingGroup[] = holdingCurrencyOrder.map(
    (code) => {
      const groupRows = holdingRows.filter((row) => row.currency === code);
      const nativeValues = groupRows
        .map((row) => row.marketValue)
        .filter((v): v is string => v != null);
      const subtotalNative =
        nativeValues.length > 0 ? sumDecimalStrings(nativeValues) : null;
      const missingBaseCount = groupRows.filter(
        (row) => row.baseValue == null,
      ).length;
      const subtotalBase =
        missingBaseCount === 0 && groupRows.length > 0
          ? sumDecimalStrings(groupRows.map((row) => row.baseValue!))
          : null;
      return {
        currency: code,
        holdings: groupRows,
        subtotalNative,
        subtotalBase,
        missingBaseCount,
      };
    },
  );

  const optionRows: ExportOptionRow[] = [];
  for (const [id, contract] of Object.entries(snapshot.optionContracts ?? {})) {
    const holding = snapshot.holdings.find((item) => item.id === id);
    if (!holding) continue;
    const underlying = snapshot.holdings.find(
      (item) => item.id === contract.underlyingId,
    );
    const exact = snapshot.accounting?.holdings[id];
    const usable = exact?.usable !== false;
    const quantity =
      snapshot.holdingTradeSummaries?.[id]?.quantity ??
      (holding.quantity != null ? String(holding.quantity) : "0");
    const closed = Number(quantity) === 0;
    if (!includeClosed && closed) continue;

    const notes: string[] = [];
    if (
      exact?.priceStatus &&
      ["unconfirmed", "provisional", "corporate_pending_price"].includes(
        exact.priceStatus,
      )
    ) {
      notes.push("参考价");
    }
    if (!usable) notes.push("待核对");
    if (closed) notes.push("已平仓");

    optionRows.push({
      id,
      underlyingId: contract.underlyingId,
      underlyingName: underlying?.name ?? contract.underlyingId,
      underlyingSymbol: underlying?.symbol ?? "",
      name: holding.name,
      currency: holding.currency,
      account: contract.account,
      optionType: contract.optionType,
      side: contract.side,
      strike: contract.strike,
      expiresOn: contract.expiresOn,
      multiplier: contract.multiplier,
      quantity,
      marketValue: usable
        ? (exact?.marketValue ?? String(holding.marketValue))
        : null,
      unrealizedProfit: usable ? (exact?.unrealizedProfit ?? null) : null,
      settledProfit: usable ? (exact?.settledProfit ?? null) : null,
      usable,
      closed,
      notes,
    });
  }

  const cashHoldings = snapshot.holdings.filter(
    (item) => item.assetClass === "现金",
  );
  const cashAmountOf = (item: Holding) =>
    snapshot.cashBalances?.find((b) => b.holdingId === item.id)?.amount ??
    snapshot.accounting?.holdings[item.id]?.marketValue ??
    String(item.marketValue);

  const cashCurrencyOrder = Array.from(
    new Set(cashHoldings.map((item) => item.currency)),
  ).sort((a, b) =>
    a === baseCurrency ? -1 : b === baseCurrency ? 1 : a.localeCompare(b),
  );

  const cashGroups: ExportCashGroup[] = cashCurrencyOrder.map((code) => {
    const groupHoldings = cashHoldings
      .filter((item) => item.currency === code)
      .sort(
        (a, b) =>
          Number(cashAmountOf(b)) - Number(cashAmountOf(a)) ||
          a.name.localeCompare(b.name, "zh-CN"),
      );
    const accounts: ExportCashRow[] = groupHoldings.map((item) => {
      const amount = cashAmountOf(item);
      const cashBalance = snapshot.cashBalances?.find(
        (b) => b.holdingId === item.id,
      );
      const exact = snapshot.accounting?.holdings[item.id];
      const fxRate = resolveFxRate(item, baseCurrency, exact);
      registerFx(item, fxRate);

      let baseValue: string | null = null;
      if (item.currency === baseCurrency) {
        baseValue = amount;
      } else if (Number(amount) === 0) {
        baseValue = "0";
      } else if (fxRate != null) {
        baseValue = multiplyDecimalStrings(amount, fxRate);
      }

      const confirmedOn = cashBalance?.confirmedOn || item.valuationDate || "";
      const needsReconciliation = Boolean(cashBalance?.needsReconciliation);
      const notes: string[] = [];
      if (needsReconciliation) notes.push("待核对");
      if (
        item.currency !== baseCurrency &&
        baseValue == null &&
        Number(amount) !== 0
      ) {
        notes.push("缺少汇率");
      }

      return {
        id: item.id,
        name: item.name,
        currency: item.currency,
        amount,
        fxRate,
        baseValue,
        weightPct: computeWeightPct(baseValue, totalAssets),
        confirmedOn,
        needsReconciliation,
        notes,
      };
    });
    const subtotalNative = sumDecimalStrings(accounts.map((a) => a.amount));
    const missingBaseCount = accounts.filter((a) => a.baseValue == null).length;
    const subtotalBase =
      missingBaseCount === 0 && accounts.length > 0
        ? sumDecimalStrings(accounts.map((a) => a.baseValue!))
        : null;
    return {
      currency: code,
      accounts,
      subtotalNative,
      subtotalBase,
      missingBaseCount,
    };
  });

  const fxRates = Array.from(fxMap.values()).sort((a, b) =>
    a.currency.localeCompare(b.currency),
  );

  const issues: ExportIssueItem[] = snapshot.valuationStatus.issues.map(
    (issue) => {
      const names = issue.holdingIds
        .map((id) => snapshot.holdings.find((h) => h.id === id)?.name)
        .filter((name): name is string => Boolean(name));
      return {
        code: issue.code,
        target: names.join("、") || issue.currency || "组合数据",
        message: issue.message,
      };
    },
  );

  const totalItemCount =
    holdingRows.length + optionRows.length + cashHoldings.length;

  return {
    summary: {
      exportDate,
      exportedAt,
      baseCurrency,
      comparable,
      valuationDate,
      totalAssets,
      liabilities,
      netAssets,
      investments: {
        value: investmentsAccounting.value,
        cost: investmentsAccounting.cost,
        unrealized: investmentsAccounting.unrealized,
        realized: investmentsAccounting.realized,
      },
      cash: {
        value: cashAccounting.value,
      },
      investmentPct: calcRatio(investmentsAccounting.value.value),
      cashPct: calcRatio(cashAccounting.value.value),
      openHoldingCount,
      closedHoldingCount,
      optionCount: optionRows.length,
      cashAccountCount: cashHoldings.length,
    },
    holdingGroups,
    options: optionRows,
    cashGroups,
    fxRates,
    issues,
    totalItemCount,
  };
}

export function portfolioExportFilename(
  report: PortfolioExportReport,
  format: PortfolioExportFormat,
): string {
  const ext = format === "markdown" ? "md" : format;
  return `mario-资产清单-${report.summary.exportDate}.${ext}`;
}

function escapeCsvCell(value: string): string {
  if (/[",\r\n]/.test(value)) {
    return `"${value.replace(/"/g, '""')}"`;
  }
  return value;
}

export function formatPortfolioCsv(report: PortfolioExportReport): string {
  const base = report.summary.baseCurrency;
  const headers = [
    "分类",
    "币种",
    "名称",
    "代码",
    "类别/类型",
    "账户",
    "数量",
    "现价",
    "成本价",
    "原币金额",
    "汇率",
    `折合记账币种(${base})`,
    "占比",
    "浮动盈亏",
    "浮动盈亏率",
    "已结算收益",
    "估值/核对日期",
    "状态说明",
  ];
  const rows: string[][] = [headers];

  for (const group of report.holdingGroups) {
    for (const row of group.holdings) {
      rows.push([
        "投资持仓",
        row.currency,
        row.name,
        row.symbol,
        row.assetClass,
        row.account,
        row.quantity ?? "",
        row.currentPrice ?? "",
        row.costPrice ?? "",
        row.marketValue ?? "",
        row.fxRate ?? "",
        row.baseValue ?? "",
        row.weightPct ?? "",
        row.unrealizedProfit ?? "",
        row.unrealizedPct ?? "",
        row.settledProfit ?? "",
        row.valuationDate,
        row.notes.join("；"),
      ]);
    }
  }

  for (const opt of report.options) {
    rows.push([
      "关联期权",
      opt.currency,
      opt.name,
      opt.underlyingSymbol,
      `${opt.optionType === "call" ? "认购" : "认沽"}/${opt.side === "long" ? "多头" : "空头"}`,
      opt.account,
      opt.quantity,
      "",
      opt.strike,
      opt.marketValue ?? "",
      "",
      "",
      "",
      opt.unrealizedProfit ?? "",
      "",
      opt.settledProfit ?? "",
      opt.expiresOn,
      ["已合并计入标的持仓", ...opt.notes].join("；"),
    ]);
  }

  for (const group of report.cashGroups) {
    for (const acc of group.accounts) {
      rows.push([
        "现金与存款",
        acc.currency,
        acc.name,
        "",
        "现金/存款",
        acc.name,
        "",
        "",
        "",
        acc.amount,
        acc.fxRate ?? "",
        acc.baseValue ?? "",
        acc.weightPct ?? "",
        "",
        "",
        "",
        acc.confirmedOn,
        acc.notes.join("；"),
      ]);
    }
  }

  rows.push([
    "汇总",
    base,
    "持仓合计",
    "",
    "",
    "",
    "",
    "",
    report.summary.investments.cost.value ?? "",
    "",
    "",
    report.summary.investments.value.value ?? "",
    report.summary.investmentPct ?? "",
    report.summary.investments.unrealized.value ?? "",
    "",
    report.summary.investments.realized.value ?? "",
    report.summary.valuationDate ?? "",
    report.summary.investments.value.missing > 0
      ? `待补 ${report.summary.investments.value.missing} 项`
      : "",
  ]);

  rows.push([
    "汇总",
    base,
    "现金与存款合计",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    report.summary.cash.value.value ?? "",
    report.summary.cashPct ?? "",
    "",
    "",
    "",
    "",
    report.summary.cash.value.missing > 0
      ? `待补 ${report.summary.cash.value.missing} 项`
      : "",
  ]);

  rows.push([
    "汇总",
    base,
    "总资产",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    report.summary.totalAssets ?? "",
    report.summary.totalAssets != null ? "100.00%" : "",
    "",
    "",
    "",
    report.summary.valuationDate ?? "",
    report.summary.comparable ? "" : "部分资产汇率或估值待核对",
  ]);

  if (report.summary.liabilities != null) {
    rows.push([
      "汇总",
      base,
      "负债与净资产",
      "",
      "",
      "",
      "",
      "",
      "",
      "",
      "",
      report.summary.netAssets ?? "",
      "",
      "",
      "",
      "",
      "",
      `已扣负债 ${report.summary.liabilities}`,
    ]);
  }

  return (
    "\uFEFF" +
    rows.map((line) => line.map(escapeCsvCell).join(",")).join("\r\n") +
    "\r\n"
  );
}

function mdCell(value: string): string {
  return value.replace(/\|/g, "\\|").replace(/\r?\n/g, " ");
}

function mdTable(headers: string[], body: string[][]): string {
  const lines = [
    `| ${headers.map(mdCell).join(" | ")} |`,
    `| ${headers.map(() => "---").join(" | ")} |`,
    ...body.map((row) => `| ${row.map(mdCell).join(" | ")} |`),
  ];
  return lines.join("\n");
}

function moneyOrDash(value: string | null, currency: string): string {
  return value == null ? "—" : formatMoney(value, currency);
}

function signedMoneyOrDash(value: string | null, currency: string): string {
  return value == null
    ? "—"
    : formatSigned(value, (v) => formatMoney(v, currency));
}

export function formatPortfolioMarkdown(report: PortfolioExportReport): string {
  const { summary } = report;
  const base = summary.baseCurrency;
  const parts: string[] = [
    "# Mario 个人资产清单",
    "",
    `- 导出时间：${summary.exportedAt}`,
    `- 记账币种：${base}`,
    `- 估值基准日：${summary.valuationDate ?? "未完全对齐"}`,
    `- 覆盖范围：持仓 ${summary.openHoldingCount} 项（已清仓 ${summary.closedHoldingCount} 项）、期权 ${summary.optionCount} 项、存款账户 ${summary.cashAccountCount} 个`,
    "",
    "## 一、资产总览",
    "",
    mdTable(
      ["项目", `金额（${base}）`, "占总资产", "说明"],
      [
        [
          "总资产",
          moneyOrDash(summary.totalAssets, base),
          summary.totalAssets != null ? "100.00%" : "—",
          summary.comparable ? "已对齐" : "存在待核对或缺少汇率项",
        ],
        [
          "投资持仓市值",
          moneyOrDash(summary.investments.value.value, base),
          summary.investmentPct ?? "—",
          summary.investments.value.missing > 0
            ? `待补 ${summary.investments.value.missing} 项`
            : "",
        ],
        [
          "投资持仓成本",
          moneyOrDash(summary.investments.cost.value, base),
          "—",
          summary.investments.cost.missing > 0
            ? `待补 ${summary.investments.cost.missing} 项`
            : "",
        ],
        [
          "浮动盈亏",
          signedMoneyOrDash(summary.investments.unrealized.value, base),
          "—",
          "",
        ],
        [
          "已结算收益",
          signedMoneyOrDash(summary.investments.realized.value, base),
          "—",
          "",
        ],
        [
          "现金与存款",
          moneyOrDash(summary.cash.value.value, base),
          summary.cashPct ?? "—",
          summary.cash.value.missing > 0
            ? `待补 ${summary.cash.value.missing} 项`
            : "",
        ],
        ...(summary.liabilities != null
          ? [
              ["负债", moneyOrDash(summary.liabilities, base), "—", ""],
              [
                "净资产",
                moneyOrDash(summary.netAssets, base),
                "—",
                "总资产扣除负债",
              ],
            ]
          : []),
      ],
    ),
  ];

  if (report.issues.length > 0) {
    parts.push("", "## 二、待核对与提醒事项", "");
    for (const issue of report.issues) {
      parts.push(`- **${issue.target}**：${issue.message}`);
    }
  }

  parts.push("", "## 投资持仓明细", "");
  if (report.holdingGroups.length === 0) {
    parts.push("当前无符合条件的投资持仓。");
  } else {
    for (const group of report.holdingGroups) {
      parts.push(
        `### ${group.currency} 持仓（${group.holdings.length} 项）`,
        "",
        mdTable(
          [
            "资产",
            "代码",
            "类别",
            "持仓数",
            "现价",
            "成本价",
            `原币市值（${group.currency}）`,
            `折合 ${base}`,
            "占比",
            "浮动盈亏",
            "已结算收益",
            "估值日期",
            "状态",
          ],
          group.holdings.map((row) => [
            row.name,
            row.symbol || "—",
            row.assetClass,
            row.quantity == null ? "—" : formatNumber(row.quantity, 4),
            row.currentPrice == null
              ? "—"
              : formatNumber(row.currentPrice, 2, true),
            row.costPrice == null ? "—" : formatNumber(row.costPrice, 2, true),
            row.marketValue == null
              ? "—"
              : formatAmount(row.marketValue, row.currency),
            row.baseValue == null ? "—" : formatAmount(row.baseValue, base),
            row.weightPct ?? "—",
            row.unrealizedProfit == null
              ? "—"
              : formatSigned(row.unrealizedProfit, (v) =>
                  formatAmount(v, row.currency),
                ) + (row.unrealizedPct ? ` (${row.unrealizedPct})` : ""),
            row.settledProfit == null
              ? "—"
              : formatSigned(row.settledProfit, (v) =>
                  formatAmount(v, row.currency),
                ),
            row.valuationDate || "—",
            row.notes.join("；") || "正常",
          ]),
        ),
        "",
        `> ${group.currency} 小计：原币 ${group.subtotalNative == null ? "—" : formatMoney(group.subtotalNative, group.currency)} · 折合 ${base} ${group.subtotalBase == null ? (group.missingBaseCount > 0 ? `缺 ${group.missingBaseCount} 项汇率/估值` : "—") : formatMoney(group.subtotalBase, base)}`,
        "",
      );
    }
  }

  if (report.options.length > 0) {
    parts.push(
      "## 关联期权合约明细",
      "",
      "> 注：期权净市值与盈亏已合并计入对应标的持仓，此处仅作合约拆分展示。",
      "",
      mdTable(
        [
          "标的",
          "合约",
          "账户",
          "未平仓张数",
          "到期日",
          "净市值",
          "浮动盈亏",
          "已结算盈亏",
          "状态",
        ],
        report.options.map((opt) => [
          opt.underlyingName,
          `${opt.strike} ${opt.optionType === "call" ? "认购" : "认沽"} ${opt.side === "long" ? "多头" : "空头"} (×${opt.multiplier})`,
          opt.account || "—",
          opt.quantity,
          opt.expiresOn,
          opt.marketValue == null
            ? "—"
            : formatMoney(opt.marketValue, opt.currency),
          opt.unrealizedProfit == null
            ? "—"
            : formatSigned(opt.unrealizedProfit, (v) =>
                formatMoney(v, opt.currency),
              ),
          opt.settledProfit == null
            ? "—"
            : formatSigned(opt.settledProfit, (v) =>
                formatMoney(v, opt.currency),
              ),
          opt.notes.join("；") || "正常",
        ]),
      ),
      "",
    );
  }

  parts.push("## 现金与存款账户", "");
  if (report.cashGroups.length === 0) {
    parts.push("当前无现金或存款账户。");
  } else {
    for (const group of report.cashGroups) {
      parts.push(
        `### ${group.currency} 存款账户（${group.accounts.length} 个）`,
        "",
        mdTable(
          [
            "账户名称",
            "币种",
            `账户余额（${group.currency}）`,
            `折合 ${base}`,
            "占总资产",
            "核对日期",
            "状态",
          ],
          group.accounts.map((acc) => [
            acc.name,
            acc.currency,
            formatAmount(acc.amount, acc.currency),
            acc.baseValue == null ? "—" : formatAmount(acc.baseValue, base),
            acc.weightPct ?? "—",
            acc.confirmedOn || "—",
            acc.notes.join("；") || "正常",
          ]),
        ),
        "",
        `> ${group.currency} 小计：原币 ${formatMoney(group.subtotalNative, group.currency)} · 折合 ${base} ${group.subtotalBase == null ? (group.missingBaseCount > 0 ? `缺 ${group.missingBaseCount} 项汇率` : "—") : formatMoney(group.subtotalBase, base)}`,
        "",
      );
    }
  }

  if (report.fxRates.length > 0) {
    parts.push(
      "## 汇率参考",
      "",
      mdTable(
        ["币种", `折合 1 单位至 ${base}`, "日期", "来源"],
        report.fxRates.map((fx) => [
          fx.currency,
          fx.rate ?? "缺失",
          fx.observedOn || "—",
          fx.source || "—",
        ]),
      ),
      "",
    );
  }

  return parts.join("\n").trimEnd() + "\n";
}

function escapeHtml(value: string): string {
  return value
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

export function formatPortfolioPrintHtml(
  report: PortfolioExportReport,
  pnlScheme: "cn" | "intl" = "cn",
): string {
  const { summary } = report;
  const base = summary.baseCurrency;
  const upColor = pnlScheme === "intl" ? "#2f7350" : "#b4382f";
  const downColor = pnlScheme === "intl" ? "#b4382f" : "#2f7350";
  const pnlColor = (value: string | null) => {
    if (value == null || Number(value) === 0) return "";
    return Number(value) > 0
      ? ` style="color:${upColor}"`
      : ` style="color:${downColor}"`;
  };

  const holdingSections = report.holdingGroups
    .map(
      (group) => `
      <div class="group-block">
        <div class="group-bar">
          <strong>${escapeHtml(group.currency)} 持仓（${group.holdings.length} 项）</strong>
          <span>原币小计：${escapeHtml(group.subtotalNative == null ? "—" : formatMoney(group.subtotalNative, group.currency))} · 折合 ${escapeHtml(base)}：${escapeHtml(group.subtotalBase == null ? "待补汇率/估值" : formatMoney(group.subtotalBase, base))}</span>
        </div>
        <table>
          <thead>
            <tr>
              <th>资产</th>
              <th class="num">持仓数</th>
              <th class="num">现价 / 成本价</th>
              <th class="num">原币市值</th>
              <th class="num">折合 ${escapeHtml(base)}</th>
              <th class="num">浮动盈亏</th>
              <th class="num">已结算收益</th>
            </tr>
          </thead>
          <tbody>
            ${group.holdings
              .map(
                (row) => `
              <tr>
                <td>
                  <strong>${escapeHtml(row.name)}</strong>
                  <div class="sub">${escapeHtml([row.symbol, row.assetClass, ...row.notes].filter(Boolean).join(" · "))}</div>
                </td>
                <td class="num">${escapeHtml(row.quantity == null ? "—" : formatNumber(row.quantity, 4))}</td>
                <td class="num">
                  <div>${escapeHtml(row.currentPrice == null ? "—" : formatNumber(row.currentPrice, 2, true))}</div>
                  <div class="sub">成本 ${escapeHtml(row.costPrice == null ? "—" : formatNumber(row.costPrice, 2, true))}</div>
                </td>
                <td class="num">${escapeHtml(row.marketValue == null ? "—" : formatAmount(row.marketValue, row.currency))}</td>
                <td class="num">
                  <div>${escapeHtml(row.baseValue == null ? "—" : formatAmount(row.baseValue, base))}</div>
                  ${row.weightPct ? `<div class="sub">${escapeHtml(row.weightPct)}</div>` : ""}
                </td>
                <td class="num"${pnlColor(row.unrealizedProfit)}>
                  <div>${escapeHtml(row.unrealizedProfit == null ? "—" : formatSigned(row.unrealizedProfit, (v) => formatAmount(v, row.currency)))}</div>
                  ${row.unrealizedPct ? `<div class="sub">${escapeHtml(row.unrealizedPct)}</div>` : ""}
                </td>
                <td class="num"${pnlColor(row.settledProfit)}>${escapeHtml(row.settledProfit == null ? "—" : formatSigned(row.settledProfit, (v) => formatAmount(v, row.currency)))}</td>
              </tr>`,
              )
              .join("")}
          </tbody>
        </table>
      </div>`,
    )
    .join("");

  const optionSection =
    report.options.length > 0
      ? `
      <section>
        <h2>关联期权合约（${report.options.length} 项，净值已合并至标的持仓）</h2>
        <table>
          <thead>
            <tr>
              <th>合约</th>
              <th>账户</th>
              <th class="num">张数</th>
              <th class="num">净市值</th>
              <th class="num">浮动盈亏</th>
              <th class="num">已结算盈亏</th>
            </tr>
          </thead>
          <tbody>
            ${report.options
              .map(
                (opt) => `
              <tr>
                <td>
                  <strong>${escapeHtml(opt.underlyingName)} · ${escapeHtml(opt.strike)} ${opt.optionType === "call" ? "认购" : "认沽"} ${opt.side === "long" ? "多头" : "空头"}</strong>
                  <div class="sub">到期 ${escapeHtml(opt.expiresOn)} · 乘数 ${escapeHtml(opt.multiplier)}${opt.notes.length ? " · " + escapeHtml(opt.notes.join(" · ")) : ""}</div>
                </td>
                <td>${escapeHtml(opt.account || "—")}</td>
                <td class="num">${escapeHtml(opt.quantity)}</td>
                <td class="num">${escapeHtml(opt.marketValue == null ? "—" : formatMoney(opt.marketValue, opt.currency))}</td>
                <td class="num"${pnlColor(opt.unrealizedProfit)}>${escapeHtml(opt.unrealizedProfit == null ? "—" : formatSigned(opt.unrealizedProfit, (v) => formatMoney(v, opt.currency)))}</td>
                <td class="num"${pnlColor(opt.settledProfit)}>${escapeHtml(opt.settledProfit == null ? "—" : formatSigned(opt.settledProfit, (v) => formatMoney(v, opt.currency)))}</td>
              </tr>`,
              )
              .join("")}
          </tbody>
        </table>
      </section>`
      : "";

  const cashSections = report.cashGroups
    .map(
      (group) => `
      <div class="group-block">
        <div class="group-bar">
          <strong>${escapeHtml(group.currency)} 存款账户（${group.accounts.length} 个）</strong>
          <span>原币小计：${escapeHtml(formatMoney(group.subtotalNative, group.currency))} · 折合 ${escapeHtml(base)}：${escapeHtml(group.subtotalBase == null ? "待补汇率" : formatMoney(group.subtotalBase, base))}</span>
        </div>
        <table>
          <thead>
            <tr>
              <th>账户名称</th>
              <th>币种</th>
              <th class="num">账户余额</th>
              <th class="num">折合 ${escapeHtml(base)}</th>
              <th class="num">核对日期</th>
            </tr>
          </thead>
          <tbody>
            ${group.accounts
              .map(
                (acc) => `
              <tr>
                <td>
                  <strong>${escapeHtml(acc.name)}</strong>
                  ${acc.notes.length ? `<div class="sub">${escapeHtml(acc.notes.join(" · "))}</div>` : ""}
                </td>
                <td>${escapeHtml(acc.currency)}</td>
                <td class="num">${escapeHtml(formatAmount(acc.amount, acc.currency))}</td>
                <td class="num">${escapeHtml(acc.baseValue == null ? "—" : formatAmount(acc.baseValue, base))}</td>
                <td class="num">${escapeHtml(acc.confirmedOn || "—")}</td>
              </tr>`,
              )
              .join("")}
          </tbody>
        </table>
      </div>`,
    )
    .join("");

  return `<!DOCTYPE html>
<html lang="zh-CN">
<head>
  <meta charset="utf-8" />
  <title>${escapeHtml(portfolioExportFilename(report, "pdf"))}</title>
  <style>
    @page { size: A4; margin: 14mm; }
    * { box-sizing: border-box; }
    body {
      margin: 0;
      color: #16283b;
      font-family: "Inter", -apple-system, BlinkMacSystemFont, "PingFang SC", "Hiragino Sans GB", "Noto Sans SC", "Microsoft YaHei", sans-serif;
      font-size: 12px;
      line-height: 1.5;
      background: #fff;
    }
    header.hero {
      display: flex;
      justify-content: space-between;
      align-items: flex-end;
      padding: 16px 20px;
      border-radius: 10px;
      background: #162d49;
      color: #f5f8fd;
      margin-bottom: 14px;
    }
    header.hero h1 { margin: 0 0 4px; font-size: 20px; }
    header.hero p { margin: 0; font-size: 11px; color: #b8cce6; }
    .hero-total { text-align: right; }
    .hero-total span { display: block; font-size: 11px; color: #b8cce6; }
    .hero-total strong { font-size: 22px; font-variant-numeric: tabular-nums; }
    .kpis {
      display: grid;
      grid-template-columns: repeat(4, 1fr);
      gap: 10px;
      margin-bottom: 16px;
    }
    .kpi {
      border: 1px solid #dce4ee;
      border-radius: 8px;
      padding: 10px 12px;
      background: #f8fafd;
    }
    .kpi span { display: block; font-size: 11px; color: #53667b; }
    .kpi strong { display: block; margin-top: 3px; font-size: 15px; font-variant-numeric: tabular-nums; }
    .kpi small { display: block; font-size: 10px; color: #687a8d; }
    h2 { font-size: 14px; margin: 16px 0 8px; border-left: 3px solid #315bb1; padding-left: 8px; }
    .group-block { margin-bottom: 12px; break-inside: avoid-page; }
    .group-bar {
      display: flex;
      justify-content: space-between;
      align-items: center;
      padding: 6px 10px;
      background: #eef3f9;
      border: 1px solid #dce4ee;
      border-bottom: 0;
      border-radius: 6px 6px 0 0;
      font-size: 11px;
    }
    table { width: 100%; border-collapse: collapse; margin-bottom: 10px; }
    th, td { border: 1px solid #dce4ee; padding: 6px 8px; text-align: left; vertical-align: top; }
    th { background: #f5f8fc; font-weight: 600; color: #34475b; font-size: 11px; }
    td.num, th.num { text-align: right; font-variant-numeric: tabular-nums; white-space: nowrap; }
    tr { break-inside: avoid; }
    .sub { font-size: 10px; color: #687a8d; margin-top: 2px; }
    .issues { border: 1px solid #e6cfa3; background: #fdf8ee; padding: 8px 12px; border-radius: 6px; margin-bottom: 14px; }
    .issues ul { margin: 4px 0 0; padding-left: 16px; }
    .fx-bar { font-size: 11px; color: #53667b; border-top: 1px solid #dce4ee; padding-top: 8px; margin-top: 14px; }
  </style>
</head>
<body>
  <header class="hero">
    <div>
      <h1>mario · 个人资产清单</h1>
      <p>导出时间：${escapeHtml(summary.exportedAt)} · 记账币种：${escapeHtml(base)} · 估值日期：${escapeHtml(summary.valuationDate ?? "未对齐")}</p>
    </div>
    <div class="hero-total">
      <span>总资产（${escapeHtml(base)}）</span>
      <strong>${escapeHtml(moneyOrDash(summary.totalAssets, base))}</strong>
      ${summary.liabilities != null ? `<span>净资产 ${escapeHtml(moneyOrDash(summary.netAssets, base))} · 已扣负债 ${escapeHtml(moneyOrDash(summary.liabilities, base))}</span>` : ""}
    </div>
  </header>
  <div class="kpis">
    <div class="kpi">
      <span>持仓市值</span>
      <strong>${escapeHtml(moneyOrDash(summary.investments.value.value, base))}</strong>
      <small>${escapeHtml(summary.investmentPct ? `占总资产 ${summary.investmentPct}` : "—")}</small>
    </div>
    <div class="kpi">
      <span>现金与存款</span>
      <strong>${escapeHtml(moneyOrDash(summary.cash.value.value, base))}</strong>
      <small>${escapeHtml(summary.cashPct ? `占总资产 ${summary.cashPct}` : "—")}</small>
    </div>
    <div class="kpi">
      <span>浮动盈亏</span>
      <strong${pnlColor(summary.investments.unrealized.value)}>${escapeHtml(signedMoneyOrDash(summary.investments.unrealized.value, base))}</strong>
      <small>成本 ${escapeHtml(moneyOrDash(summary.investments.cost.value, base))}</small>
    </div>
    <div class="kpi">
      <span>已结算收益</span>
      <strong${pnlColor(summary.investments.realized.value)}>${escapeHtml(signedMoneyOrDash(summary.investments.realized.value, base))}</strong>
      <small>持仓 ${summary.openHoldingCount} 项 · 存款 ${summary.cashAccountCount} 户</small>
    </div>
  </div>
  ${
    report.issues.length > 0
      ? `<div class="issues"><strong>待核对提醒（${report.issues.length} 项）</strong><ul>${report.issues
          .map(
            (item) =>
              `<li>${escapeHtml(item.target)}：${escapeHtml(item.message)}</li>`,
          )
          .join("")}</ul></div>`
      : ""
  }
  <section>
    <h2>投资持仓明细</h2>
    ${holdingSections || '<p class="sub">当前无符合条件的投资持仓。</p>'}
  </section>
  ${optionSection}
  <section>
    <h2>现金与存款账户</h2>
    ${cashSections || '<p class="sub">当前无现金或存款账户。</p>'}
  </section>
  ${
    report.fxRates.length > 0
      ? `<div class="fx-bar">汇率参考（至 ${escapeHtml(base)}）：${report.fxRates
          .map(
            (fx) =>
              `${escapeHtml(fx.currency)} = ${escapeHtml(fx.rate ?? "缺失")}${fx.observedOn ? ` (${escapeHtml(fx.observedOn)})` : ""}`,
          )
          .join(" ｜ ")}</div>`
      : ""
  }
</body>
</html>`;
}

export function printPortfolioReport(report: PortfolioExportReport): void {
  const scheme =
    document.documentElement.dataset.pnl === "intl" ? "intl" : "cn";
  const html = formatPortfolioPrintHtml(report, scheme);
  const frame = document.createElement("iframe");
  frame.setAttribute("aria-hidden", "true");
  frame.style.position = "fixed";
  frame.style.right = "0";
  frame.style.bottom = "0";
  frame.style.width = "0";
  frame.style.height = "0";
  frame.style.border = "0";
  document.body.appendChild(frame);
  const cleanup = () => {
    window.setTimeout(() => frame.remove(), 1000);
  };
  const win = frame.contentWindow;
  if (!win) {
    frame.remove();
    throw new Error("打印窗口不可用");
  }
  win.document.open();
  win.document.write(html);
  win.document.close();
  win.focus();
  win.addEventListener("afterprint", cleanup, { once: true });
  win.print();
  cleanup();
}
