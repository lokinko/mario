import { describe, expect, it } from "vitest";
import emptySnapshot from "../../test/emptySnapshot.json";
import type { Snapshot } from "../../types/user";
import { emptyHolding } from "./forms";
import {
  buildPortfolioExportReport,
  formatPortfolioCsv,
  formatPortfolioMarkdown,
  formatPortfolioPrintHtml,
  multiplyDecimalStrings,
  portfolioExportFilename,
  subtractDecimalStrings,
  sumDecimalStrings,
} from "./portfolioExport";

const baseSnapshot = emptySnapshot as Snapshot;

function makeSampleSnapshot(): Snapshot {
  const s = structuredClone(baseSnapshot);
  s.profile = {
    ...s.profile,
    baseCurrency: "CNY",
    liabilities: 50000,
    providedFields: ["liabilities"],
    exactAmounts: {
      monthlyIncome: "20000",
      monthlyExpense: "8000",
      emergencyFund: "100000",
      liabilities: "50000.25",
    },
  };
  s.valuationStatus = {
    baseCurrency: "CNY",
    comparable: false,
    missingFxHoldings: ["hk-cash"],
    undatedHoldingCount: 0,
    valuationDates: ["2026-12-05"],
    alignedValuationDate: "2026-12-05",
    issues: [
      {
        code: "missingFxRate",
        holdingIds: ["hk-cash"],
        currency: "HKD",
        message: "缺少 HKD 汇率",
      },
    ],
  };
  s.holdings = [
    {
      ...emptyHolding("CNY"),
      id: "stock-a",
      name: "招商,银行",
      symbol: "600036.SS",
      assetClass: "股票",
      quantity: 1000,
      currentPrice: 35,
      costPrice: 30,
      marketValue: 35000,
      costBasis: 30000,
      valuationDate: "2026-12-05",
    },
    {
      ...emptyHolding("USD"),
      id: "stock-us",
      name: "Apple|Inc",
      symbol: "AAPL",
      assetClass: "股票",
      quantity: 10,
      currentPrice: 200,
      costPrice: 150,
      marketValue: 2000,
      costBasis: 1500,
      fxRateToBase: 7.2,
      fxRateSource: "ECB",
      fxRateObservedOn: "2026-12-05",
      valuationDate: "2026-12-05",
    },
    {
      ...emptyHolding("USD"),
      id: "opt-1",
      name: "Apple Call",
      symbol: "AAPL261218C210",
      assetClass: "期权",
      quantity: 1,
      marketValue: 500,
      costBasis: 300,
    },
    {
      ...emptyHolding("CNY"),
      id: "closed-1",
      name: "已清仓证券",
      symbol: "000001.SZ",
      assetClass: "股票",
      quantity: 0,
      marketValue: 0,
      costBasis: 0,
    },
    {
      ...emptyHolding("CNY"),
      id: "unusable-1",
      name: "待核对股票",
      symbol: "600000.SS",
      assetClass: "股票",
      quantity: 100,
      marketValue: 1000,
      costBasis: 900,
    },
    {
      ...emptyHolding("CNY"),
      id: "cmb-cash",
      name: "招商银行活期",
      assetClass: "现金",
      marketValue: 40000,
      valuationDate: "2026-12-04",
    },
    {
      ...emptyHolding("HKD"),
      id: "hk-cash",
      name: "港币现金",
      assetClass: "现金",
      marketValue: 1000,
      fxRateToBase: null,
      valuationDate: "2026-12-04",
    },
    {
      ...emptyHolding("EUR"),
      id: "eur-zero",
      name: "欧元零户",
      assetClass: "现金",
      marketValue: 0,
      fxRateToBase: null,
      valuationDate: "2026-12-04",
    },
  ];
  s.optionContracts = {
    "opt-1": {
      underlyingId: "stock-us",
      account: "IBKR",
      optionType: "call",
      side: "long",
      strike: "210",
      expiresOn: "2026-12-18",
      multiplier: "100",
    },
  };
  s.stockOptionTotals = {
    "stock-us": {
      marketValue: "2500",
      costBasis: "1800",
      unrealizedProfit: "700",
      settledProfit: "120",
      optionSettledProfit: "20",
      optionUnrealizedProfit: "200",
      usable: true,
      openContracts: 1,
    },
  };
  s.holdingTradeSummaries = {
    "stock-a": {
      account: "华泰证券",
      quantity: "1000",
      costBasis: "30000",
      averageCost: "30",
      realizedProfit: "500",
      dividendIncome: "1000",
      settledProfit: "1500",
      totalFees: "10",
      totalTaxes: "5",
      netCashFlow: "-28500",
      profits: {},
      cashFlows: {},
    },
    "closed-1": {
      account: "华泰证券",
      quantity: "0",
      costBasis: "0",
      averageCost: "0",
      realizedProfit: "880",
      dividendIncome: "0",
      settledProfit: "880",
      totalFees: "5",
      totalTaxes: "0",
      netCashFlow: "880",
      profits: {},
      cashFlows: {},
    },
    "opt-1": {
      account: "IBKR",
      quantity: "1",
      costBasis: "300",
      averageCost: "3",
      realizedProfit: "20",
      dividendIncome: "0",
      settledProfit: "20",
      totalFees: "1",
      totalTaxes: "0",
      netCashFlow: "-300",
      profits: {},
      cashFlows: {},
    },
  };
  s.cashBalances = [
    {
      currency: "CNY",
      holdingId: "cmb-cash",
      amount: "40000.50",
      baselineId: "b1",
      confirmedOn: "2026-12-05",
      confirmedAt: "2026-12-05T10:00:00Z",
      needsReconciliation: false,
    },
    {
      currency: "HKD",
      holdingId: "hk-cash",
      amount: "1000",
      baselineId: "b2",
      confirmedOn: "2026-12-04",
      confirmedAt: "2026-12-04T10:00:00Z",
      needsReconciliation: true,
    },
    {
      currency: "EUR",
      holdingId: "eur-zero",
      amount: "0",
      baselineId: "b3",
      confirmedOn: "2026-12-04",
      confirmedAt: "2026-12-04T10:00:00Z",
      needsReconciliation: false,
    },
  ];
  s.accounting = {
    totalValue: null,
    holdings: {
      "stock-a": {
        priceStatus: "confirmed",
        marketValue: "35000",
        costBasis: "30000",
        quantity: "1000",
        costPrice: "30",
        currentPrice: "35",
        fxRate: "1",
        unrealizedProfit: "5000",
        settledProfit: "1500",
        usable: true,
      },
      "stock-us": {
        priceStatus: "unconfirmed",
        marketValue: "2000",
        costBasis: "1500",
        quantity: "10",
        costPrice: "150",
        currentPrice: "200",
        fxRate: "7.2",
        unrealizedProfit: "500",
        settledProfit: "100",
        usable: true,
      },
      "opt-1": {
        priceStatus: "provisional",
        marketValue: "500",
        costBasis: "300",
        quantity: "1",
        costPrice: "3",
        currentPrice: "5",
        fxRate: "7.2",
        unrealizedProfit: "200",
        settledProfit: "20",
        usable: true,
      },
      "unusable-1": {
        priceStatus: "unconfirmed",
        marketValue: "1000",
        costBasis: "900",
        quantity: "100",
        costPrice: "9",
        currentPrice: "10",
        fxRate: "1",
        unrealizedProfit: "100",
        settledProfit: "0",
        usable: false,
      },
      "cmb-cash": {
        priceStatus: "confirmed",
        marketValue: "40000.50",
        costBasis: "40000.50",
        quantity: null,
        costPrice: null,
        currentPrice: null,
        fxRate: "1",
        unrealizedProfit: null,
        settledProfit: null,
        usable: true,
      },
      "hk-cash": {
        priceStatus: "confirmed",
        marketValue: "1000",
        costBasis: "1000",
        quantity: null,
        costPrice: null,
        currentPrice: null,
        fxRate: null,
        unrealizedProfit: null,
        settledProfit: null,
        usable: true,
      },
    },
    investments: {
      value: { value: "53000", missing: 1 },
      cost: { value: "42960", missing: 1 },
      unrealized: { value: "10040", missing: 1 },
      realized: { value: "2364", missing: 1 },
    },
    cash: {
      value: { value: "40000.50", missing: 1 },
      cost: { value: "40000.50", missing: 1 },
      unrealized: { value: "0", missing: 0 },
      realized: { value: "0", missing: 0 },
    },
  };
  return s;
}

describe("decimal string helpers", () => {
  it("computes exact sum, product, and difference without binary float error", () => {
    expect(sumDecimalStrings(["0.1", "0.2", "invalid"])).toBe("0.3");
    expect(multiplyDecimalStrings("2500", "7.2")).toBe("18000");
    expect(multiplyDecimalStrings("-12.34", "0.5")).toBe("-6.17");
    expect(subtractDecimalStrings("100000", "50000.25")).toBe("49999.75");
  });
});

describe("buildPortfolioExportReport", () => {
  const fixedNow = new Date(2026, 11, 6, 14, 5, 0);

  it("builds exact multi-currency report, excludes closed holdings by default, and flags missing FX/unusable items", () => {
    const snapshot = makeSampleSnapshot();
    const report = buildPortfolioExportReport(snapshot, { now: fixedNow });

    expect(report.summary.exportDate).toBe("2026-12-06");
    expect(report.summary.exportedAt).toBe("2026-12-06 14:05");
    expect(report.summary.totalAssets).toBeNull();
    expect(report.summary.liabilities).toBe("50000.25");
    expect(report.summary.netAssets).toBeNull();
    expect(report.summary.openHoldingCount).toBe(3);
    expect(report.summary.closedHoldingCount).toBe(1);
    expect(report.summary.optionCount).toBe(1);
    expect(report.summary.cashAccountCount).toBe(3);

    expect(report.holdingGroups.map((g) => g.currency)).toEqual(["CNY", "USD"]);
    const cnyHoldings = report.holdingGroups[0];
    expect(cnyHoldings.holdings.map((h) => h.id)).toEqual([
      "stock-a",
      "unusable-1",
    ]);
    expect(cnyHoldings.subtotalNative).toBe("35000");
    expect(cnyHoldings.subtotalBase).toBeNull();
    expect(cnyHoldings.missingBaseCount).toBe(1);

    const unusable = cnyHoldings.holdings[1];
    expect(unusable.usable).toBe(false);
    expect(unusable.marketValue).toBeNull();
    expect(unusable.baseValue).toBeNull();
    expect(unusable.notes).toContain("待核对");

    const usdHoldings = report.holdingGroups[1];
    expect(usdHoldings.holdings).toHaveLength(1);
    const apple = usdHoldings.holdings[0];
    // Merged with stockOptionTotals (2500 USD * 7.2 = 18000 CNY).
    expect(apple.marketValue).toBe("2500");
    expect(apple.baseValue).toBe("18000");
    expect(apple.notes).toEqual(["含关联期权", "参考价"]);
    expect(usdHoldings.subtotalBase).toBe("18000");

    // Options are itemized separately without being double-counted as stock rows.
    expect(report.options).toHaveLength(1);
    expect(report.options[0].underlyingName).toBe("Apple|Inc");

    // Cash groups: CNY, EUR, HKD (base first, then alphabetical)
    expect(report.cashGroups.map((g) => g.currency)).toEqual([
      "CNY",
      "EUR",
      "HKD",
    ]);
    const eurZero = report.cashGroups[1].accounts[0];
    expect(eurZero.baseValue).toBe("0");
    expect(eurZero.notes).not.toContain("缺少汇率");

    const hkCash = report.cashGroups[2].accounts[0];
    expect(hkCash.baseValue).toBeNull();
    expect(hkCash.notes).toEqual(["待核对", "缺少汇率"]);
    expect(report.cashGroups[2].subtotalBase).toBeNull();
    expect(report.cashGroups[2].missingBaseCount).toBe(1);

    expect(report.fxRates.map((f) => f.currency)).toEqual([
      "EUR",
      "HKD",
      "USD",
    ]);
  });

  it("includes closed holdings when includeClosed is true", () => {
    const snapshot = makeSampleSnapshot();
    const report = buildPortfolioExportReport(snapshot, {
      includeClosed: true,
      now: fixedNow,
    });
    const cnyHoldings = report.holdingGroups[0];
    const closed = cnyHoldings.holdings.find((h) => h.id === "closed-1");
    expect(closed).toBeDefined();
    expect(closed?.closed).toBe(true);
    expect(closed?.notes).toContain("已清仓");
    expect(closed?.settledProfit).toBe("880");
  });

  it("computes totalAssets, netAssets, and allocation weights when comparable", () => {
    const s = structuredClone(baseSnapshot);
    s.profile.liabilities = 100;
    s.profile.exactAmounts = {
      monthlyIncome: "0",
      monthlyExpense: "0",
      emergencyFund: "0",
      liabilities: "100",
    };
    s.holdings = [
      {
        ...emptyHolding("CNY"),
        id: "h1",
        name: "沪深300",
        assetClass: "基金",
        quantity: 100,
        marketValue: 600,
        costBasis: 500,
      },
      {
        ...emptyHolding("CNY"),
        id: "c1",
        name: "银行活期",
        assetClass: "现金",
        marketValue: 400,
      },
    ];
    s.accounting = {
      totalValue: "1000",
      holdings: {
        h1: {
          priceStatus: "confirmed",
          marketValue: "600",
          costBasis: "500",
          quantity: "100",
          costPrice: "5",
          currentPrice: "6",
          fxRate: "1",
          unrealizedProfit: "100",
          settledProfit: "0",
          usable: true,
        },
        c1: {
          priceStatus: "confirmed",
          marketValue: "400",
          costBasis: "400",
          quantity: null,
          costPrice: null,
          currentPrice: null,
          fxRate: "1",
          unrealizedProfit: null,
          settledProfit: null,
          usable: true,
        },
      },
      investments: {
        value: { value: "600", missing: 0 },
        cost: { value: "500", missing: 0 },
        unrealized: { value: "100", missing: 0 },
        realized: { value: "0", missing: 0 },
      },
      cash: {
        value: { value: "400", missing: 0 },
        cost: { value: "400", missing: 0 },
        unrealized: { value: "0", missing: 0 },
        realized: { value: "0", missing: 0 },
      },
    };
    const report = buildPortfolioExportReport(s, { now: fixedNow });
    expect(report.summary.totalAssets).toBe("1000");
    expect(report.summary.netAssets).toBe("900");
    expect(report.summary.investmentPct).toBe("60.00%");
    expect(report.summary.cashPct).toBe("40.00%");
    expect(report.holdingGroups[0].holdings[0].weightPct).toBe("60.00%");
    expect(report.cashGroups[0].accounts[0].weightPct).toBe("40.00%");
  });
});

describe("portfolio text/print formatters", () => {
  const fixedNow = new Date(2026, 11, 6, 14, 5, 0);

  it("formats filename for each export format", () => {
    const report = buildPortfolioExportReport(makeSampleSnapshot(), {
      now: fixedNow,
    });
    expect(portfolioExportFilename(report, "pdf")).toBe(
      "mario-资产清单-2026-12-06.pdf",
    );
    expect(portfolioExportFilename(report, "csv")).toBe(
      "mario-资产清单-2026-12-06.csv",
    );
    expect(portfolioExportFilename(report, "markdown")).toBe(
      "mario-资产清单-2026-12-06.md",
    );
  });

  it("formats UTF-8 BOM CSV with escaped commas and complete sections", () => {
    const report = buildPortfolioExportReport(makeSampleSnapshot(), {
      now: fixedNow,
    });
    const csv = formatPortfolioCsv(report);
    expect(csv.startsWith("\uFEFF")).toBe(true);
    expect(csv).toContain('"招商,银行"');
    expect(csv).toContain("关联期权,USD,Apple Call");
    expect(csv).toContain("现金与存款,CNY,招商银行活期");
    expect(csv).toContain("汇总,CNY,总资产");
    expect(csv).toContain("已扣负债 50000.25");
  });

  it("formats Markdown report with escaped pipe cells and structured sections", () => {
    const report = buildPortfolioExportReport(makeSampleSnapshot(), {
      now: fixedNow,
    });
    const md = formatPortfolioMarkdown(report);
    expect(md).toContain("# Mario 个人资产清单");
    expect(md).toContain("## 一、资产总览");
    expect(md).toContain("## 二、待核对与提醒事项");
    expect(md).toContain("Apple\\|Inc");
    expect(md).toContain("## 关联期权合约明细");
    expect(md).toContain("## 现金与存款账户");
    expect(md).toContain("## 汇率参考");
  });

  it("escapes HTML special characters in printable HTML output", () => {
    const s = makeSampleSnapshot();
    s.holdings[0].name = "<script>alert(1)</script>";
    const report = buildPortfolioExportReport(s, { now: fixedNow });
    const html = formatPortfolioPrintHtml(report, "cn");
    expect(html).not.toContain("<script>alert(1)</script>");
    expect(html).toContain("&lt;script&gt;alert(1)&lt;/script&gt;");
  });
});
