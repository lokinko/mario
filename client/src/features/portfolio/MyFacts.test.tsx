// @vitest-environment jsdom
import { expect, it, vi } from "vitest";
import * as api from "../../api/portfolio";
import * as F from "../../test/fixtures";
import { MyFacts } from "./MyFacts";
<<<<<<< HEAD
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
=======
import * as portfolioApi from "../../api/portfolio";
import type {
  HoldingTrade,
  HoldingTradeSummary,
  Snapshot,
} from "../../types/user";
import fixture from "../../test/emptySnapshot.json";
import { emptyHolding } from "./forms";
import { resetPortfolioMetricsCache } from "./portfolioMetricsCache";
import { formatMoney } from "../../lib/format";
vi.mock("../../api/portfolio", () => ({
  getDividendIncome: vi.fn().mockResolvedValue({
    baseCurrency: "CNY",
    since: "2025-09-13",
    value: "0",
    assetsPct: null,
    missing: [],
  }),
  getAllocation: vi.fn().mockResolvedValue({
    baseCurrency: "CNY",
    byClass: [],
    byIndustry: [],
    missing: 0,
  }),
  getFinancialHistory: vi
    .fn()
    .mockResolvedValue({ records: [], quarantine: null }),
  ensureDailyAssets: vi.fn().mockResolvedValue({
    timezone: "Asia/Shanghai",
    today: "2026-09-13",
    records: [],
    nextBefore: null,
  }),
  getDailyAssets: vi.fn().mockResolvedValue({
    timezone: "Asia/Shanghai",
    today: "2026-09-13",
    records: [],
    nextBefore: null,
  }),
  updateHoldingAmount: vi.fn(),
  saveProfile: vi.fn(),
  saveHolding: vi.fn(),
  updateHolding: vi.fn(),
  deleteHolding: vi.fn(),
  refreshSecurityPrices: vi.fn(),
  getFxSettings: vi.fn(),
}));
beforeEach(() => {
  vi.mocked(portfolioApi.getFinancialHistory).mockResolvedValue({
    records: [],
    quarantine: null,
  });
  vi.mocked(portfolioApi.getFxSettings).mockResolvedValue({
    baseCurrency: "CNY",
    checkedAt: 0,
    requestedOn: "",
    quotes: [],
    manual: {},
    error: "",
  });
  vi.mocked(portfolioApi.getDailyAssets).mockResolvedValue({
    timezone: "UTC",
    today: "2026-09-13",
    records: [],
    nextBefore: null,
  });
  vi.mocked(portfolioApi.getAllocation).mockResolvedValue({
    baseCurrency: "CNY",
    byClass: [],
    byIndustry: [],
    missing: 0,
  });
  vi.mocked(portfolioApi.getDividendIncome).mockResolvedValue({
    baseCurrency: "CNY",
    since: "2025-09-13",
    value: "0",
    assetsPct: null,
    missing: [],
  });
});
afterEach(() => {
  cleanup();
  resetPortfolioMetricsCache();
  vi.resetAllMocks();
  vi.restoreAllMocks();
});
const snapshot = fixture as Snapshot;

function editAsset(name: string) {
  fireEvent.click(screen.getByRole("button", { name: name + "更多操作" }));
  fireEvent.click(screen.getByRole("menuitem", { name: "编辑 " + name }));
}
function deleteAsset(name: string) {
  fireEvent.click(screen.getByRole("button", { name: name + "更多操作" }));
  fireEvent.click(screen.getByRole("menuitem", { name: "删除 " + name }));
}
it("groups holdings by currency and searches without changing portfolio totals or saving data", async () => {
  const holdings = [
    {
      ...emptyHolding("USD"),
      id: "apple",
      name: "Apple",
      symbol: "AAPL",
      quantity: 10,
      marketValue: 100,
      costBasis: 80,
      fxRateToBase: 7,
    },
    {
      ...emptyHolding(),
      id: "fund",
      name: "宽基基金",
      symbol: "159915.SZ",
      quantity: 20,
      marketValue: 300,
      costBasis: 200,
    },
  ];
  const view = mount({ ...snapshot, holdings });
  const list = screen.getByRole("table", { name: "持仓列表" });
  expect(within(list).getAllByRole("columnheader")).toHaveLength(7);
  expect(
    within(list).getByRole("columnheader", { name: "已结算收益" }),
  ).toBeTruthy();
  expect(
    within(list)
      .getAllByRole("rowgroup")
      .map((group) => group.getAttribute("aria-label")),
  ).toEqual(["CNY 持仓", "USD 持仓"]);
  expect(
    within(within(list).getByRole("rowgroup", { name: "CNY 持仓" })).getByRole(
      "button",
      { name: "查看 宽基基金" },
    ),
  ).toBeTruthy();
  expect(
    within(within(list).getByRole("rowgroup", { name: "USD 持仓" })).getByRole(
      "button",
      { name: "查看 Apple" },
    ),
  ).toBeTruthy();
  const overview = await screen.findByLabelText("投资持仓概览");
  const totals = overview.textContent;
  const search = screen.getByRole("searchbox", { name: "搜索持仓" });
  fireEvent.change(search, { target: { value: " aapl " } });
  expect(within(list).getByRole("button", { name: "查看 Apple" })).toBeTruthy();
  expect(
    within(list).queryByRole("button", { name: "查看 宽基基金" }),
  ).toBeNull();
  expect(overview.textContent).toBe(totals);
  fireEvent.change(search, { target: { value: "cny" } });
  expect(
    within(list).getByRole("button", { name: "查看 宽基基金" }),
  ).toBeTruthy();
  fireEvent.change(search, { target: { value: "找不到" } });
  expect(within(list).getByText("没有找到匹配的持仓。")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "清除筛选" }));
  expect(screen.queryByRole("combobox", { name: "持仓排序" })).toBeNull();
  const order = () =>
    Array.from(
      view.container.querySelectorAll(".investment-assets .asset-name strong"),
    ).map((el) => el.textContent);
  fireEvent.click(screen.getByRole("button", { name: /当前市值/ }));
  expect(order()).toEqual(["宽基基金", "Apple"]);
  fireEvent.click(screen.getByRole("button", { name: /当前市值/ }));
  expect(order()).toEqual(["宽基基金", "Apple"]);
  expect(portfolioApi.updateHoldingAmount).not.toHaveBeenCalled();
  expect(portfolioApi.updateHolding).not.toHaveBeenCalled();
});

it("sorts within currency groups and reorders after values or trade dates change", async () => {
  const holdings = [
    { ...emptyHolding(), id: "old", name: "较早清仓", quantity: 0 },
    {
      ...emptyHolding(),
      id: "small",
      name: "小额持仓",
      quantity: 1,
      marketValue: 100,
    },
    { ...emptyHolding(), id: "new", name: "近期清仓", quantity: 0 },
    {
      ...emptyHolding(),
      id: "large",
      name: "大额持仓",
      quantity: 10,
      marketValue: 1000,
    },
  ];
  const trades: HoldingTrade[] = ["old", "new"].map((id, index) => ({
    id: `trade-${id}`,
    holdingId: id,
    kind: "sell",
    currency: "CNY",
    occurredOn: index ? "2026-10-12" : "2026-10-10",
    sequence: 1,
    quantity: "1",
    price: "1",
    grossAmount: "1",
    fees: "0",
    taxes: "0",
    account: "账户",
    externalId: "",
    note: "",
    createdAt: "2026-10-13T12:00:00Z",
    updatedAt: "2026-10-13T12:00:00Z",
  }));
  const next = {
    ...snapshot,
    holdings,
    holdingTrades: trades,
    holdingTradeSummaries: {
      old: {
        settledProfit: "0",
        cashFlows: {},
        profits: {},
      } as HoldingTradeSummary,
      new: {
        settledProfit: "0",
        cashFlows: {},
        profits: {},
      } as HoldingTradeSummary,
    },
>>>>>>> main
  };
});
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
  F.render(<MyFacts snapshot={sample()} onUpdate={vi.fn()} flash={vi.fn()} />);
  const tb = F.within(F.screen.getByRole("table", { name: "持仓列表" }));
  expect(tb.getByText("招商银行")).toBeTruthy();
  expect(tb.getByText("Apple")).toBeTruthy();
  expect(tb.queryByText("已清仓")).toBeNull();
  const q = F.screen.getByPlaceholderText(/搜索/);
  F.fill(q, "Apple");
  expect(tb.queryByText("招商银行")).toBeNull();
  F.fill(q, "");
  F.fill(F.screen.getByRole("combobox", { name: "持仓排序" }), "name");
  expect(api.saveHolding).not.toHaveBeenCalled();
});
it("switches between holdings and savings tabs, refreshes prices, and opens export drawer", async () => {
  const s = sample();
  vi.mocked(api.refreshSecurityPrices).mockResolvedValue({
    snapshot: s,
    updatedCount: 1,
    errors: [],
  });
  F.render(<MyFacts snapshot={s} onUpdate={vi.fn()} flash={vi.fn()} />);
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
  vi.mocked(portfolioApi.getAllocation).mockResolvedValue({
    baseCurrency: "CNY",
    byClass: [{ label: "股票", value: "600", pct: "100" }],
    byIndustry: [{ label: "银行", value: "600", pct: "100" }],
    missing: 0,
  });
  mount();
  await screen.findByRole("img");
  expect(portfolioApi.getAllocation).toHaveBeenCalledTimes(1);
  fireEvent.click(screen.getByRole("tab", { name: "存款与收支" }));
  fireEvent.click(screen.getByRole("tab", { name: "投资持仓" }));
  expect(screen.getByRole("img")).toBeTruthy();
  expect(portfolioApi.getAllocation).toHaveBeenCalledTimes(1);
});

it("omits single-currency banners and empty cash toolbar while keeping multi-currency headers and mobile sort", () => {
  const singleCurrency = structuredClone(snapshot);
  singleCurrency.holdings = [
    {
      ...emptyHolding("CNY"),
      id: "fund-1",
      name: "红利基金",
      assetClass: "基金",
      quantity: 100,
      marketValue: 300,
    },
    {
      ...emptyHolding("CNY"),
      id: "cash-1",
      name: "建设银行",
      assetClass: "现金",
      marketValue: 5000,
    },
  ];
  const view = mount(singleCurrency);
  expect(view.container.querySelector(".holdings-currency-header")).toBeNull();
  expect(view.container.querySelector(".position-filters > strong")).toBeNull();
  expect(screen.queryByRole("combobox", { name: "持仓排序" })).toBeNull();

  fireEvent.click(screen.getByRole("tab", { name: "存款与收支" }));
  expect(view.container.querySelector(".cash-toolbar")).toBeNull();
  expect(view.container.querySelector(".cash-currency-header")).toBeNull();
  expect(screen.getByRole("button", { name: "查看 建设银行" })).toBeTruthy();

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
        {
          ...emptyHolding("CNY"),
          id: "fund-2",
          name: "低市值基金",
          assetClass: "基金",
          quantity: 10,
          marketValue: 50,
        },
      ],
    });
    const sortSelect = screen.getByRole("combobox", { name: "持仓排序" });
    fireEvent.change(sortSelect, { target: { value: "value-asc" } });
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
  vi.mocked(portfolioApi.getAllocation).mockResolvedValue({
    baseCurrency: "CNY",
    byClass: [{ label: "股票", value: "1000", pct: "100" }],
    byIndustry: [{ label: "金融", value: "1000", pct: "100" }],
    missing: 0,
  });
  vi.mocked(portfolioApi.getDividendIncome).mockResolvedValue({
    baseCurrency: "CNY",
    since: "2025-09-13",
    value: "200",
    assetsPct: "2.00",
    missing: [],
  });
  const stableSnapshot: Snapshot = {
    ...structuredClone(snapshot),
    updatedAt: "2026-10-01T08:00:00Z",
    holdings: [
      {
        ...emptyHolding("CNY"),
        id: "stock-1",
        name: "招商银行",
        assetClass: "股票",
        quantity: 100,
        marketValue: 1000,
      },
    ],
  };
  const view = mount(stableSnapshot);
  await screen.findByRole("region", { name: "资产配置" });
  expect(portfolioApi.getDividendIncome).toHaveBeenCalledTimes(1);
  expect(portfolioApi.getAllocation).toHaveBeenCalledTimes(1);

  fireEvent.click(screen.getByRole("tab", { name: "存款与收支" }));
  fireEvent.click(screen.getByRole("tab", { name: "投资持仓" }));
  await screen.findByRole("region", { name: "资产配置" });
  expect(portfolioApi.getDividendIncome).toHaveBeenCalledTimes(1);
  expect(portfolioApi.getAllocation).toHaveBeenCalledTimes(1);

  const nextSnapshot: Snapshot = {
    ...stableSnapshot,
    updatedAt: "2026-10-02T08:00:00Z",
  };
  view.rerender(
    <MyFacts snapshot={nextSnapshot} onUpdate={vi.fn()} flash={vi.fn()} />,
  );
  await waitFor(() =>
    expect(portfolioApi.getDividendIncome).toHaveBeenCalledTimes(2),
  );
  await waitFor(() =>
    expect(portfolioApi.getAllocation).toHaveBeenCalledTimes(2),
  );
});
