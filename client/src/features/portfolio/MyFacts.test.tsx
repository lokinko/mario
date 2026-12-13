// @vitest-environment jsdom
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import * as api from "../../api/portfolio";
import * as F from "../../test/fixtures";
import type { Snapshot } from "../../types/user";
import { MyFacts } from "./MyFacts";
import { resetPortfolioMetricsCache } from "./portfolioMetricsCache";

vi.mock("../../api/portfolio", async () => {
  const { emptyPortfolio: p } = await import("../../test/fixtures");
  return {
    getDividendIncome: vi.fn().mockResolvedValue(p.dividend),
    getAllocation: vi.fn().mockResolvedValue(p.allocation),
    getFinancialHistory: vi.fn().mockResolvedValue(p.history),
    ensureDailyAssets: vi.fn().mockResolvedValue(p.daily),
    getDailyAssets: vi.fn().mockResolvedValue(p.daily),
    getFxSettings: vi.fn().mockResolvedValue(p.fx),
    updateHoldingAmount: vi.fn(),
    saveProfile: vi.fn(),
    saveHolding: vi.fn(),
    updateHolding: vi.fn(),
    deleteHolding: vi.fn(),
    refreshSecurityPrices: vi.fn(),
    saveHoldingTrade: vi.fn(),
    updateHoldingTrade: vi.fn(),
    deleteHoldingTrade: vi.fn(),
  };
});

beforeEach(() => {
  vi.mocked(api.getFinancialHistory).mockResolvedValue(
    F.emptyPortfolio.history,
  );
  vi.mocked(api.getFxSettings).mockResolvedValue(F.emptyPortfolio.fx);
  vi.mocked(api.getDailyAssets).mockResolvedValue(F.emptyPortfolio.daily);
  vi.mocked(api.getAllocation).mockResolvedValue(F.emptyPortfolio.allocation);
  vi.mocked(api.getDividendIncome).mockResolvedValue(F.emptyPortfolio.dividend);
});

afterEach(() => {
  F.cleanup();
  resetPortfolioMetricsCache();
  vi.clearAllMocks();
  vi.restoreAllMocks();
});

const mount = (snapshot = F.mkSnapshot()) =>
  F.render(<MyFacts snapshot={snapshot} onUpdate={vi.fn()} flash={vi.fn()} />);

function sample() {
  const cn = F.mkHolding({
    id: "cn1",
    name: "招商银行",
    symbol: "600036.SS",
    marketValue: 35000,
    costBasis: 30000,
  });
  const us = F.mkHolding({
    id: "us1",
    name: "Apple",
    symbol: "AAPL",
    currency: "USD",
    marketValue: 2000,
    costBasis: 1500,
    fxRateToBase: 7.2,
  });
  const cl = F.mkHolding({
    id: "cl1",
    name: "已清仓",
    symbol: "000001.SZ",
    quantity: 0,
    marketValue: 0,
    costBasis: 0,
  });
  const cash = F.mkHolding({
    id: "cash1",
    name: "招行活期",
    symbol: "",
    assetClass: "现金",
    marketValue: 40000,
    costBasis: 0,
    quantity: null,
    costPrice: null,
    currentPrice: null,
  });
  return F.mkSnapshot({
    holdings: [cn, us, cl, cash],
    holdingTradeSummaries: {
      cl1: F.mkTradeSummary({
        quantity: "0",
        costBasis: "0",
        averageCost: "0",
        settledProfit: "500",
      }),
    },
    accounting: {
      totalValue: "89400",
      holdings: {
        cn1: F.mkAccHolding(cn),
        us1: F.mkAccHolding(us),
        cl1: F.mkAccHolding(cl),
        cash1: F.mkAccHolding(cash),
      },
      investments: F.mkTotals("49400", "40800", "8600", "500"),
      cash: F.mkTotals("40000", "40000"),
    },
  });
}

it("groups holdings by currency, filters/sorts without saving, and toggles closed positions", () => {
  mount(sample());
  const tb = F.within(F.screen.getByRole("table", { name: "持仓列表" }));
  expect(tb.getByText("招商银行")).toBeTruthy();
  expect(tb.getByText("Apple")).toBeTruthy();
  expect(tb.queryByText("已清仓")).toBeNull();
  const q = F.screen.getByPlaceholderText(/搜索/);
  F.fill(q, "Apple");
  expect(tb.queryByText("招商银行")).toBeNull();
  F.fill(q, "");
  expect(F.screen.queryByRole("combobox", { name: "持仓排序" })).toBeNull();
  F.click(/当前市值/);
  F.click(/已清仓/);
  expect(tb.getByRole("button", { name: "查看 已清仓" })).toBeTruthy();
  expect(api.saveHolding).not.toHaveBeenCalled();
});

it("switches between holdings and savings tabs, refreshes prices, and opens export drawer", async () => {
  const s = sample();
  vi.mocked(api.refreshSecurityPrices).mockResolvedValue({
    snapshot: s,
    updatedCount: 1,
    errors: [],
  });
  mount(s);
  F.click("刷新");
  await F.waitFor(() =>
    expect(api.refreshSecurityPrices).toHaveBeenCalledOnce(),
  );
  F.click("导出资产");
  expect(F.screen.getByRole("dialog", { name: "导出资产清单" })).toBeTruthy();
  F.click("取消");
  F.click("存款与收支", "tab");
  expect(F.screen.getByText("招行活期")).toBeTruthy();
});

it("validates and saves profile facts and deposit accounts, and handles holding deletion", async () => {
  const s = sample();
  vi.mocked(api.saveProfile).mockResolvedValue(s);
  vi.mocked(api.deleteHolding).mockResolvedValue(F.mkSnapshot());
  vi.spyOn(window, "confirm").mockReturnValue(true);
  F.render(
    <MyFacts
      snapshot={s}
      onUpdate={vi.fn()}
      flash={vi.fn()}
      section="savings"
    />,
  );
  F.click(/添加存款/);
  expect(F.screen.getByRole("dialog")).toBeTruthy();
  F.click("关闭详情");
  F.click("保存收支");
  await F.waitFor(() => expect(api.saveProfile).toHaveBeenCalled());
});

it("keeps holdings tab components mounted across tab switches without re-fetching allocation", async () => {
  vi.mocked(api.getAllocation).mockResolvedValue({
    baseCurrency: "CNY",
    byClass: [{ label: "股票", value: "600", pct: "100" }],
    byIndustry: [{ label: "银行", value: "600", pct: "100" }],
    missing: 0,
  });
  mount();
  await F.screen.findByRole("img");
  expect(api.getAllocation).toHaveBeenCalledTimes(1);
  F.click("存款与收支", "tab");
  F.click("投资持仓", "tab");
  expect(F.screen.getByRole("img")).toBeTruthy();
  expect(api.getAllocation).toHaveBeenCalledTimes(1);
});

it("omits single-currency banners and empty cash toolbar while keeping multi-currency headers and mobile sort", () => {
  const singleCurrency = F.mkSnapshot({
    holdings: [
      F.mkHolding({
        id: "fund-1",
        name: "红利基金",
        assetClass: "基金",
        quantity: 100,
        marketValue: 300,
      }),
      F.mkHolding({
        id: "cash-1",
        name: "建设银行",
        symbol: "",
        assetClass: "现金",
        marketValue: 5000,
        quantity: null,
        costPrice: null,
        currentPrice: null,
      }),
    ],
  });
  const view = mount(singleCurrency);
  expect(view.container.querySelector(".holdings-currency-header")).toBeNull();
  expect(view.container.querySelector(".position-filters > strong")).toBeNull();
  expect(F.screen.queryByRole("combobox", { name: "持仓排序" })).toBeNull();

  F.click("存款与收支", "tab");
  expect(view.container.querySelector(".cash-toolbar")).toBeNull();
  expect(view.container.querySelector(".cash-currency-header")).toBeNull();
  expect(F.screen.getByRole("button", { name: "查看 建设银行" })).toBeTruthy();

  view.unmount();
  const matchMedia = vi.fn().mockReturnValue({
    matches: true,
    media: "(max-width: 600px)",
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
  });
  vi.stubGlobal("matchMedia", matchMedia);
  try {
    const mobileView = mount({
      ...singleCurrency,
      holdings: [
        ...singleCurrency.holdings,
        F.mkHolding({
          id: "fund-2",
          name: "低市值基金",
          assetClass: "基金",
          quantity: 10,
          marketValue: 50,
        }),
      ],
    });
    const sortSelect = F.screen.getByRole("combobox", { name: "持仓排序" });
    F.fireEvent.change(sortSelect, { target: { value: "value-asc" } });
    const names = Array.from(
      mobileView.container.querySelectorAll(
        ".investment-assets .asset-name strong",
      ),
    ).map((el) => el.textContent);
    expect(names).toEqual(["低市值基金", "红利基金"]);
  } finally {
    vi.unstubAllGlobals();
  }
});

it("deduplicates dividend income and allocation requests across tab switches for the same snapshot", async () => {
  vi.mocked(api.getAllocation).mockResolvedValue({
    baseCurrency: "CNY",
    byClass: [{ label: "股票", value: "1000", pct: "100" }],
    byIndustry: [{ label: "金融", value: "1000", pct: "100" }],
    missing: 0,
  });
  vi.mocked(api.getDividendIncome).mockResolvedValue({
    baseCurrency: "CNY",
    since: "2025-09-13",
    value: "200",
    assetsPct: "2.00",
    missing: [],
  });
  const stableSnapshot: Snapshot = F.mkSnapshot({
    updatedAt: "2026-10-01T08:00:00Z",
    holdings: [
      F.mkHolding({
        id: "stock-1",
        name: "招商银行",
        assetClass: "股票",
        quantity: 100,
        marketValue: 1000,
      }),
    ],
  });
  const view = mount(stableSnapshot);
  await F.screen.findByRole("region", { name: "资产配置" });
  expect(api.getDividendIncome).toHaveBeenCalledTimes(1);
  expect(api.getAllocation).toHaveBeenCalledTimes(1);

  F.click("存款与收支", "tab");
  F.click("投资持仓", "tab");
  await F.screen.findByRole("region", { name: "资产配置" });
  expect(api.getDividendIncome).toHaveBeenCalledTimes(1);
  expect(api.getAllocation).toHaveBeenCalledTimes(1);

  const nextSnapshot: Snapshot = {
    ...stableSnapshot,
    updatedAt: "2026-10-02T08:00:00Z",
  };
  view.rerender(
    <MyFacts snapshot={nextSnapshot} onUpdate={vi.fn()} flash={vi.fn()} />,
  );
  await F.waitFor(() => expect(api.getDividendIncome).toHaveBeenCalledTimes(2));
  await F.waitFor(() => expect(api.getAllocation).toHaveBeenCalledTimes(2));
});
