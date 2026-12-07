import { FinancialRequestError } from "../../api/portfolio/financialRequest";
// @vitest-environment jsdom
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { MyFacts } from "./MyFacts";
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
  };
  const view = mount(next);
  const order = () =>
    Array.from(
      view.container.querySelectorAll(".investment-assets .asset-name strong"),
    ).map((el) => el.textContent);
  await screen.findByLabelText("投资持仓概览");
  expect(order()).toEqual(["大额持仓", "小额持仓"]);
  fireEvent.click(screen.getByRole("button", { name: "已清仓 2 项 ›" }));
  expect(order()).toEqual(["大额持仓", "小额持仓", "近期清仓", "较早清仓"]);
  view.rerender(
    <MyFacts
      snapshot={{
        ...next,
        holdings: holdings.map((h) =>
          h.id === "small" ? { ...h, marketValue: 2000 } : h,
        ),
        holdingTrades: trades.map((t) =>
          t.holdingId === "old" ? { ...t, occurredOn: "2026-10-13" } : t,
        ),
      }}
      onUpdate={vi.fn()}
      flash={vi.fn()}
    />,
  );
  expect(order()).toEqual(["小额持仓", "大额持仓", "较早清仓", "近期清仓"]);
  fireEvent.click(screen.getByRole("button", { name: "收起已清仓 2 项 ›" }));
  expect(order()).toEqual(["小额持仓", "大额持仓"]);
});

it("hides closed positions until expanded without changing the full portfolio overview", async () => {
  const closed = {
    ...emptyHolding(),
    id: "closed",
    name: "中国银行",
    quantity: 0,
    marketValue: 0,
  };
  const open = {
    ...emptyHolding(),
    id: "open",
    name: "持有基金",
    quantity: 100,
    marketValue: 1000,
    costBasis: 800,
  };
  const view = mount({
    ...snapshot,
    holdings: [closed, open],
    accounting: {
      ...snapshot.accounting!,
      investments: {
        ...snapshot.accounting!.investments,
        realized: { value: "1190", missing: 0 },
      },
    },
    holdingTradeSummaries: {
      closed: { settledProfit: "1190" } as HoldingTradeSummary,
    },
  });
  await screen.findByLabelText("投资持仓概览");
  expect(screen.queryByRole("button", { name: "查看 中国银行" })).toBeNull();
  expect(screen.getByRole("button", { name: "查看 持有基金" })).toBeTruthy();
  expect(screen.getByLabelText("投资持仓概览").textContent).toContain(
    `+${formatMoney(1190)}`,
  );
  const overview = screen.getByLabelText("投资持仓概览").textContent;
  fireEvent.click(screen.getByRole("button", { name: "已清仓 1 项 ›" }));
  expect(screen.getByRole("button", { name: "查看 持有基金" })).toBeTruthy();
  expect(screen.getByLabelText("投资持仓概览").textContent).toBe(overview);
  expect(screen.getByRole("button", { name: "查看 中国银行" })).toBeTruthy();
  expect(
    screen
      .getByRole("button", { name: "收起已清仓 1 项 ›" })
      .getAttribute("aria-expanded"),
  ).toBe("true");
  fireEvent.click(screen.getByRole("button", { name: "收起已清仓 1 项 ›" }));
  fireEvent.change(screen.getByRole("searchbox", { name: "搜索持仓" }), {
    target: { value: "中国银行" },
  });
  expect(screen.queryByRole("button", { name: "查看 中国银行" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "清除筛选" }));
  view.rerender(
    <MyFacts
      snapshot={{
        ...snapshot,
        holdings: [{ ...closed, quantity: 100, marketValue: 677 }, open],
        holdingTradeSummaries: {
          closed: { settledProfit: "1190" } as HoldingTradeSummary,
        },
      }}
      onUpdate={vi.fn()}
      flash={vi.fn()}
    />,
  );
  expect(screen.queryByRole("button", { name: /已清仓.*项/ })).toBeNull();
  expect(screen.getByRole("button", { name: "查看 中国银行" })).toBeTruthy();
  expect(screen.getByRole("button", { name: "查看 持有基金" })).toBeTruthy();
  view.rerender(
    <MyFacts
      snapshot={{
        ...snapshot,
        holdings: [closed],
        holdingTradeSummaries: {
          closed: { settledProfit: "1190" } as HoldingTradeSummary,
        },
      }}
      onUpdate={vi.fn()}
      flash={vi.fn()}
    />,
  );
  expect(screen.queryByRole("button", { name: "查看 中国银行" })).toBeNull();
  expect(screen.getByText("暂无未清仓持仓。")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "已清仓 1 项 ›" }));
  expect(screen.getByRole("button", { name: "查看 中国银行" })).toBeTruthy();
});

it("prioritizes holdings without reserving space for exchange rates", () => {
  const { container } = render(
    <MyFacts
      snapshot={{
        ...snapshot,
        holdings: [{ ...emptyHolding("HKD"), id: "hk", name: "港币账户" }],
      }}
      onUpdate={vi.fn()}
      flash={vi.fn()}
    />,
  );
  const panels = Array.from(container.querySelectorAll(".panel"));
  expect(
    panels[0].contains(screen.getByRole("table", { name: "持仓列表" })),
  ).toBe(true);
  expect(screen.queryByRole("region", { name: "汇率设置" })).toBeNull();
});

it("adds investments only by recording trades and keeps exchange rates accessible in header", () => {
  mount();
  fireEvent.click(screen.getByRole("tab", { name: "投资持仓" }));
  expect(screen.queryByRole("button", { name: "添加持仓" })).toBeNull();
  expect(screen.getByRole("button", { name: "查看汇率" })).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "记录交易" }));
  expect(screen.getByRole("dialog", { name: "记录交易" })).toBeTruthy();
});

it("keeps exchange rates accessible in header and omits duplicate cash overview on savings tab", () => {
  mount();
  fireEvent.click(screen.getByRole("tab", { name: "存款与收支" }));
  expect(screen.getByRole("button", { name: "查看汇率" })).toBeTruthy();
  expect(screen.queryByRole("region", { name: "现金概览" })).toBeNull();
});

it("refreshes prices and displays the source date and partial failures", async () => {
  const holding = {
    ...emptyHolding("CNY"),
    id: "quoted",
    name: "股票",
    assetClass: "股票" as const,
    symbol: "600519.SS",
    quantity: 100,
    currentPrice: 1000,
    marketValue: 100000,
  };
  const value = {
    ...snapshot,
    holdings: [holding],
    priceRefreshErrors: ["另一个标的暂时不可用"],
    holdingValuations: [
      {
        holdingId: holding.id,
        symbol: holding.symbol,
        quantity: 100,
        unitPrice: 1000,
        marketValue: 100000,
        currency: "CNY",
        requestedOn: "2026-10-12",
        observedOn: "2026-10-09",
        stalenessDays: 3,
        providerCode: "yahoo_daily_close",
        providerName: "Yahoo Finance",
        exchange: "SHH",
        micCode: "",
        instrumentType: "EQUITY",
        priceBasis: "split_adjusted_daily_close",
        sourceUrl: "https://query1.finance.yahoo.com",
        methodologyUrl: "",
        disclaimer: "参考日收盘价",
        capturedAt: "2026-10-12T00:00:00Z",
      },
    ],
  };
  vi.mocked(portfolioApi.refreshSecurityPrices).mockResolvedValue({
    snapshot: value,
    updatedCount: 1,
    errors: value.priceRefreshErrors,
  });
  const { onUpdate } = mount(value);
  expect(screen.queryByText(/收盘 2026-10-09/)).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: /查看 / }));
  expect(screen.queryByText("行情来源")).toBeNull();
  expect(screen.queryByText(/收盘日|参考日收盘价/)).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "关闭详情" }));
  expect(screen.getByText(/部分价格更新失败，已保留原值/)).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "刷新" }));
  await waitFor(() => expect(onUpdate).toHaveBeenCalledWith(value));
  expect(screen.getByRole("alert").textContent).toContain(
    "另一个标的暂时不可用",
  );
});
function mount(value = snapshot) {
  const onUpdate = vi.fn();
  const flash = vi.fn();
  return {
    ...render(<MyFacts snapshot={value} onUpdate={onUpdate} flash={flash} />),
    onUpdate,
    flash,
  };
}
it.each([
  ["", "600519.SS"],
  ["600519.SZ", "600519.SS"],
  ["600519.SS", ""],
])(
  "edits a trade-managed security code from %s to %s",
  async (symbol, nextSymbol) => {
    const holding = {
      ...emptyHolding("CNY"),
      id: "traded",
      name: "贵州茅台",
      assetClass: "股票" as const,
      symbol,
      quantity: 100,
      costPrice: 8,
      currentPrice: 10,
      costBasis: 800,
      marketValue: 1000,
    };
    const value: Snapshot = {
      ...snapshot,
      holdings: [holding],
      holdingTrades: [
        {
          id: "buy-1",
          holdingId: holding.id,
          kind: "buy",
          occurredOn: holding.valuationDate,
          sequence: 1,
          quantity: "100",
          price: "8",
          grossAmount: "800",
          fees: "0",
          taxes: "0",
          currency: "CNY",
          account: "券商",
          externalId: "",
          note: "",
          createdAt: "2026-01-01T00:00:00Z",
          updatedAt: "2026-01-01T00:00:00Z",
        },
      ],
    };
    const updated = {
      ...value,
      holdings: [{ ...holding, symbol: nextSymbol }],
    };
    vi.mocked(portfolioApi.updateHolding).mockResolvedValue(updated);
    const { onUpdate } = mount(value);
    editAsset("贵州茅台");
    const code = screen.getByRole("textbox", {
      name: "证券代码（自动价格，选填）",
    }) as HTMLInputElement;
    expect(code.readOnly).toBe(false);
    for (const name of ["成本价（选填） CNY", "持仓数 份 / 股 / 单位"]) {
      expect(
        (screen.getByRole("spinbutton", { name }) as HTMLInputElement).readOnly,
      ).toBe(true);
    }
    fireEvent.change(code, { target: { value: nextSymbol } });
    fireEvent.click(screen.getByRole("button", { name: "保存这笔资产" }));
    const { id, ...input } = holding;
    await waitFor(() =>
      expect(portfolioApi.updateHolding).toHaveBeenCalledWith(
        id,
        expect.objectContaining({
          ...input,
          symbol: nextSymbol,
        }),
      ),
    );
    expect(onUpdate).toHaveBeenCalledWith(updated);
  },
);

it("updates the manual OPPO price without rounding or recomputing execution costs", async () => {
  const holding = {
    ...emptyHolding("CNY"),
    id: "oppo",
    name: "OPPO 股票",
    assetClass: "股票" as const,
    quantity: 17,
    costPrice: 221.91 / 17,
    costBasis: 221.91,
    currentPrice: 20,
    marketValue: 340,
  };
  const trades: HoldingTrade[] = [
    { quantity: "10", price: "10", grossAmount: "100", fees: "2" },
    { quantity: "7", price: "17.13", grossAmount: "119.91", fees: "0" },
  ].map((values, index) => ({
    ...values,
    id: `buy-${index}`,
    holdingId: holding.id,
    kind: "buy",
    occurredOn: holding.valuationDate,
    sequence: index + 1,
    taxes: "0",
    currency: "CNY",
    account: "内部股票账户",
    externalId: "",
    note: "",
    createdAt: "2026-01-01T00:00:00Z",
    updatedAt: "2026-01-01T00:00:00Z",
  }));
  const updated = {
    ...snapshot,
    holdings: [
      { ...holding, currentPrice: 30.12345678, marketValue: 512.09876526 },
    ],
    holdingTrades: trades,
  };
  vi.mocked(portfolioApi.updateHolding).mockResolvedValue(updated);
  const { onUpdate } = mount({
    ...snapshot,
    holdings: [holding],
    holdingTrades: trades,
  });
  editAsset("OPPO 股票");
  const price = screen.getByRole("spinbutton", { name: "当前价格 CNY" });
  expect((price as HTMLInputElement).readOnly).toBe(false);
  fireEvent.focus(price);
  fireEvent.change(price, { target: { value: "30.12345678" } });
  fireEvent.blur(price);
  expect((price as HTMLInputElement).value).toBe("30.12345678");
  fireEvent.click(screen.getByRole("button", { name: "保存这笔资产" }));
  const { id, ...input } = holding;
  await waitFor(() =>
    expect(portfolioApi.updateHolding).toHaveBeenCalledWith(
      id,
      expect.objectContaining({
        ...input,
        currentPrice: 30.12345678,
        marketValue: holding.quantity * 30.12345678,
      }),
    ),
  );
  expect(onUpdate).toHaveBeenCalledWith(updated);
});

it("only asks for monthly facts and preserves existing investment preferences", async () => {
  vi.mocked(portfolioApi.saveProfile).mockResolvedValue(snapshot);
  mount();
  fireEvent.click(screen.getByRole("tab", { name: "存款与收支" }));
  expect(screen.getAllByRole("spinbutton")).toHaveLength(6);
  expect(screen.getByRole("spinbutton", { name: "负债 CNY" })).toBeTruthy();
  expect(screen.getByRole("spinbutton", { name: "备用金 CNY" })).toBeTruthy();
  fireEvent.change(screen.getByRole("spinbutton", { name: "月收入 CNY" }), {
    target: { value: "8000" },
  });
  fireEvent.click(screen.getByRole("button", { name: "保存收支" }));
  await waitFor(() =>
    expect(portfolioApi.saveProfile).toHaveBeenCalledWith(
      expect.objectContaining({
        ...snapshot.profile,
        monthlyIncome: 8000,
      }),
    ),
  );
});
it("preserves an unsaved exact monthly amount when switching Ant Design categories", () => {
  mount();
  fireEvent.click(screen.getByRole("tab", { name: "存款与收支" }));
  fireEvent.change(screen.getByRole("spinbutton", { name: "月收入 CNY" }), {
    target: { value: "8000.12345678" },
  });
  fireEvent.click(screen.getByRole("tab", { name: "投资持仓" }));
  expect(screen.getByRole("tabpanel", { name: "投资持仓" })).toBeTruthy();
  fireEvent.click(screen.getByRole("tab", { name: "存款与收支" }));
  expect(
    (screen.getByRole("spinbutton", { name: "月收入 CNY" }) as HTMLInputElement)
      .value,
  ).toBe("8000.12345678");
  expect(portfolioApi.saveProfile).not.toHaveBeenCalled();
});
it("stores deposits once as cash holdings, without adding them again to the profile", async () => {
  vi.mocked(portfolioApi.saveHolding).mockResolvedValue(snapshot);
  mount();
  fireEvent.click(screen.getByRole("tab", { name: "存款与收支" }));
  fireEvent.click(screen.getByRole("button", { name: "添加存款账户" }));
  expect(screen.queryByRole("spinbutton", { name: /持仓成本/ })).toBeNull();
  fireEvent.change(screen.getByRole("textbox", { name: "账户名称" }), {
    target: { value: "招商银行" },
  });
  fireEvent.change(screen.getByRole("spinbutton", { name: "当前金额 CNY" }), {
    target: { value: "50000" },
  });
  fireEvent.click(screen.getByRole("button", { name: "保存这笔资产" }));
  await waitFor(() =>
    expect(portfolioApi.saveHolding).toHaveBeenCalledWith(
      expect.objectContaining({
        name: "招商银行",
        assetClass: "现金",
        marketValue: 50000,
      }),
    ),
  );
  expect(portfolioApi.saveProfile).not.toHaveBeenCalled();
});
it("edits all investment preferences at the unified facts entry and validates before submission", async () => {
  vi.mocked(portfolioApi.saveProfile).mockResolvedValue(snapshot);
  mount();
  fireEvent.click(screen.getByRole("tab", { name: "存款与收支" }));
  const horizon = screen.getByRole("spinbutton", { name: "投资期限 年" });
  fireEvent.change(horizon, { target: { value: "81" } });
  fireEvent.submit(horizon.closest("form")!);
  expect(portfolioApi.saveProfile).not.toHaveBeenCalled();
  fireEvent.change(horizon, { target: { value: "12" } });
  fireEvent.change(
    screen.getByRole("spinbutton", { name: "可承受最大回撤 %" }),
    { target: { value: "20" } },
  );
  fireEvent.change(screen.getByRole("combobox", { name: "记账币种" }), {
    target: { value: "USD" },
  });
  expect(screen.getByRole("spinbutton", { name: "月收入 USD" })).toBeTruthy();
  const confirm = vi.spyOn(window, "confirm").mockReturnValueOnce(false);
  fireEvent.submit(horizon.closest("form")!);
  expect(confirm).toHaveBeenCalledOnce();
  expect(portfolioApi.saveProfile).not.toHaveBeenCalled();
  confirm.mockReturnValueOnce(true);
  fireEvent.submit(horizon.closest("form")!);
  await waitFor(() =>
    expect(portfolioApi.saveProfile).toHaveBeenCalledWith(
      expect.objectContaining({
        horizonYears: 12,
        maxDrawdownPct: 20,
        baseCurrency: "USD",
      }),
    ),
  );
});
it("preserves the user's entered balance on failure and keeps existing cost and target intact", async () => {
  const holding = {
    ...emptyHolding(),
    id: "existing",
    name: "已有基金",
    marketValue: 1000,
    costBasis: 750,
    targetPct: 12,
  };
  vi.mocked(portfolioApi.updateHolding).mockRejectedValue(
    new Error("保存失败"),
  );
  mount({ ...snapshot, holdings: [holding] });
  fireEvent.click(screen.getByRole("tab", { name: "投资持仓" }));
  editAsset("已有基金");
  fireEvent.change(screen.getByRole("spinbutton", { name: "当前市值 CNY" }), {
    target: { value: "1200" },
  });
  fireEvent.click(screen.getByRole("button", { name: "保存这笔资产" }));
  await screen.findByRole("alert");
  expect(screen.getByDisplayValue("1200")).toBeTruthy();
  expect(portfolioApi.updateHolding).toHaveBeenCalledWith(
    "existing",
    expect.objectContaining({
      marketValue: 1200,
      costBasis: 750,
      targetPct: 12,
    }),
  );
});
it("creates a named foreign-currency deposit account and accepts zero without an FX rate", async () => {
  vi.mocked(portfolioApi.saveHolding).mockResolvedValue(snapshot);
  mount();
  fireEvent.click(screen.getByRole("tab", { name: "存款与收支" }));
  expect(screen.getByText("还没有存款账户")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "添加存款账户" }));
  fireEvent.change(screen.getByRole("textbox", { name: "账户名称" }), {
    target: { value: "汇丰美元" },
  });
  fireEvent.change(screen.getByRole("combobox", { name: "币种" }), {
    target: { value: "USD" },
  });
  const input = screen.getByRole("spinbutton", { name: "当前金额 USD" });
  const save = screen.getByRole("button", { name: "保存这笔资产" });
  expect((save as HTMLButtonElement).disabled).toBe(true);
  fireEvent.change(input, { target: { value: "0" } });
  expect((save as HTMLButtonElement).disabled).toBe(false);
  fireEvent.click(save);
  await waitFor(() =>
    expect(portfolioApi.saveHolding).toHaveBeenCalledWith(
      expect.objectContaining({
        name: "汇丰美元",
        marketValue: 0,
        currency: "USD",
        fxRateToBase: null,
      }),
    ),
  );
});

it("keeps asset categories fixed while an asset form is open, then unlocks on cancel", () => {
  mount();
  fireEvent.click(screen.getByRole("tab", { name: "存款与收支" }));
  fireEvent.click(screen.getByRole("button", { name: "添加存款账户" }));
  expect(
    screen.getByRole("tab", { name: "投资持仓" }).getAttribute("aria-disabled"),
  ).toBe("true");
  fireEvent.click(screen.getByRole("button", { name: "关闭详情" }));
  expect(
    screen.getByRole("tab", { name: "投资持仓" }).getAttribute("aria-disabled"),
  ).not.toBe("true");
});

it("blocks negative monthly facts and re-enables saving after correction", async () => {
  vi.mocked(portfolioApi.saveProfile).mockResolvedValue(snapshot);
  mount();
  fireEvent.click(screen.getByRole("tab", { name: "存款与收支" }));
  const input = screen.getByRole("spinbutton", { name: "月收入 CNY" });
  fireEvent.change(input, { target: { value: "-1" } });
  expect(
    (screen.getByRole("button", { name: "保存收支" }) as HTMLButtonElement)
      .disabled,
  ).toBe(true);
  expect(portfolioApi.saveProfile).not.toHaveBeenCalled();
  fireEvent.change(input, { target: { value: "8000" } });
  fireEvent.click(screen.getByRole("button", { name: "保存收支" }));
  await waitFor(() => expect(portfolioApi.saveProfile).toHaveBeenCalledOnce());
});

it("blocks invalid asset amounts even when a form is submitted with Enter", () => {
  mount();
  fireEvent.click(screen.getByRole("tab", { name: "存款与收支" }));
  fireEvent.click(screen.getByRole("button", { name: "添加存款账户" }));
  fireEvent.change(screen.getByRole("textbox", { name: "账户名称" }), {
    target: { value: "微信零钱" },
  });
  fireEvent.change(screen.getByRole("spinbutton", { name: "当前金额 CNY" }), {
    target: { value: "1000000000000001" },
  });
  const save = screen.getByRole("button", { name: "保存这笔资产" });
  expect((save as HTMLButtonElement).disabled).toBe(true);
  fireEvent.submit(save.closest("form")!);
  expect(portfolioApi.saveHolding).not.toHaveBeenCalled();
});

const investment = {
  ...emptyHolding(),
  id: "investment",
  name: "指数基金",
  marketValue: 1000,
};

it("records investment cost in the holding's currency and shows the saved profit", async () => {
  const saved = {
    ...investment,
    currency: "USD",
    costBasis: 800,
    targetPct: 12,
  };
  const updated = { ...snapshot, holdings: [saved] };
  vi.mocked(portfolioApi.updateHolding).mockResolvedValue(updated);
  const { onUpdate, flash, rerender } = mount({
    ...snapshot,
    holdings: [{ ...saved, costBasis: 0 }],
  });
  expect(screen.getByText("成本待补")).toBeTruthy();
  editAsset("指数基金");
  fireEvent.change(
    screen.getByRole("spinbutton", { name: "持仓总成本（选填） USD" }),
    { target: { value: "800" } },
  );
  fireEvent.click(screen.getByRole("button", { name: "保存这笔资产" }));
  const { id, ...input } = saved;
  await waitFor(() =>
    expect(portfolioApi.updateHolding).toHaveBeenCalledWith(
      id,
      expect.objectContaining(input),
    ),
  );
  expect(onUpdate).toHaveBeenCalledWith(updated);
  rerender(<MyFacts snapshot={updated} onUpdate={onUpdate} flash={flash} />);
  expect(screen.getByRole("button", { name: "查看 指数基金" })).toBeTruthy();
  expect(screen.getByText("+25.00%")).toBeTruthy();
  expect(screen.queryByText("成本待补")).toBeNull();
});

it("blocks negative or excessive costs, then allows clearing an unrecorded cost", async () => {
  vi.mocked(portfolioApi.updateHolding).mockResolvedValue(snapshot);
  mount({ ...snapshot, holdings: [{ ...investment, costBasis: 800 }] });
  editAsset("指数基金");
  const cost = screen.getByRole("spinbutton", {
    name: "持仓总成本（选填） CNY",
  });
  const save = screen.getByRole("button", { name: "保存这笔资产" });
  expect((cost as HTMLInputElement).value).toBe("800");
  for (const value of ["-1", "1000000000000001"]) {
    fireEvent.change(cost, { target: { value } });
    expect((save as HTMLButtonElement).disabled).toBe(true);
    fireEvent.submit(save.closest("form")!);
    expect(portfolioApi.updateHolding).not.toHaveBeenCalled();
  }
  fireEvent.change(cost, { target: { value: "" } });
  expect((save as HTMLButtonElement).disabled).toBe(false);
  fireEvent.click(save);
  await waitFor(() =>
    expect(portfolioApi.updateHolding).toHaveBeenCalledWith(
      investment.id,
      expect.objectContaining({ costBasis: 0, marketValue: 1000 }),
    ),
  );
});

it("preserves an edited cost after a save failure", async () => {
  vi.mocked(portfolioApi.updateHolding).mockRejectedValue(
    new Error("保存失败"),
  );
  mount({ ...snapshot, holdings: [investment] });
  editAsset("指数基金");
  const cost = screen.getByRole("spinbutton", {
    name: "持仓总成本（选填） CNY",
  });
  fireEvent.change(cost, { target: { value: "800" } });
  fireEvent.click(screen.getByRole("button", { name: "保存这笔资产" }));
  await screen.findByRole("alert");
  expect((cost as HTMLInputElement).value).toBe("800");
  expect(portfolioApi.updateHolding).toHaveBeenCalledWith(
    investment.id,
    expect.objectContaining({ costBasis: 800 }),
  );
});

it("leaves holdings unchanged when deletion is cancelled", () => {
  const confirm = vi.spyOn(window, "confirm").mockReturnValue(false);
  const { onUpdate } = mount({ ...snapshot, holdings: [investment] });
  deleteAsset("指数基金");
  expect(confirm).toHaveBeenCalledWith(expect.stringContaining("指数基金"));
  expect(portfolioApi.deleteHolding).not.toHaveBeenCalled();
  expect(onUpdate).not.toHaveBeenCalled();
  expect(screen.getByRole("button", { name: "查看 指数基金" })).toBeTruthy();
});

it("refreshes the portfolio after deletion and closes the deleted asset's edit form", async () => {
  vi.spyOn(window, "confirm").mockReturnValue(true);
  vi.mocked(portfolioApi.deleteHolding).mockResolvedValue(snapshot);
  const { onUpdate, flash, rerender } = mount({
    ...snapshot,
    holdings: [investment],
  });
  editAsset("指数基金");
  fireEvent.click(screen.getByRole("button", { name: "关闭详情" }));
  deleteAsset("指数基金");
  await waitFor(() => expect(onUpdate).toHaveBeenCalledWith(snapshot));
  expect(portfolioApi.deleteHolding).toHaveBeenCalledExactlyOnceWith(
    "investment",
    "",
  );
  expect(flash).toHaveBeenCalledWith("资产已删除");
  expect(screen.queryByRole("region", { name: "记录资产" })).toBeNull();
  rerender(<MyFacts snapshot={snapshot} onUpdate={onUpdate} flash={flash} />);
  expect(screen.queryByRole("button", { name: "删除 指数基金" })).toBeNull();
  expect(screen.getByText("还没有持仓")).toBeTruthy();
});

it("shows deletion failures and allows retrying without losing the holding", async () => {
  vi.spyOn(window, "confirm").mockReturnValue(true);
  vi.mocked(portfolioApi.deleteHolding).mockRejectedValueOnce(
    new Error("网络中断"),
  );
  const { onUpdate } = mount({ ...snapshot, holdings: [investment] });
  deleteAsset("指数基金");
  expect((await screen.findByRole("alert")).textContent).toContain("删除失败");
  expect(onUpdate).not.toHaveBeenCalled();
  vi.mocked(portfolioApi.deleteHolding).mockResolvedValue(snapshot);
  deleteAsset("指数基金");
  await waitFor(() => expect(onUpdate).toHaveBeenCalledWith(snapshot));
  expect(portfolioApi.deleteHolding).toHaveBeenCalledTimes(2);
});

const recordedPosition = () => ({
  ...snapshot,
  holdings: [investment],
  holdingRevisions: { [investment.id]: "position-v1" },
  holdingTrades: [
    {
      id: "recorded-buy",
      holdingId: investment.id,
      kind: "buy",
      currency: "CNY",
      occurredOn: "2026-01-01",
      sequence: 1,
      quantity: "10",
      price: "10",
      grossAmount: "100",
      fees: "0",
      taxes: "0",
      account: "测试账户",
      externalId: "",
      note: "",
      createdAt: "2026-01-01T00:00:00Z",
      updatedAt: "2026-01-01T00:00:00Z",
    } satisfies HoldingTrade,
  ],
});

it("deletes a position with executions from its details menu without affecting deposits", async () => {
  const confirm = vi.spyOn(window, "confirm").mockReturnValue(true);
  let resolve!: (value: Snapshot) => void;
  vi.mocked(portfolioApi.deleteHolding).mockImplementationOnce(
    () => new Promise((done) => (resolve = done)),
  );
  const { onUpdate, rerender, flash } = mount(recordedPosition());
  expect(screen.getByRole("button", { name: "指数基金更多操作" })).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "查看 指数基金" }));
  fireEvent.click(screen.getByRole("button", { name: "更多持仓操作" }));
  fireEvent.click(screen.getByRole("menuitem", { name: "删除持仓" }));
  expect(confirm).toHaveBeenCalledExactlyOnceWith(
    expect.stringMatching(/1 笔交易.*存款余额保持不变/s),
  );
  expect(portfolioApi.deleteHolding).toHaveBeenCalledExactlyOnceWith(
    investment.id,
    "position-v1",
  );
  expect(
    (
      screen.getByRole("button", { name: "编辑交易" }) as HTMLButtonElement
    ).matches(":disabled"),
  ).toBe(true);
  resolve(snapshot);
  await waitFor(() => expect(onUpdate).toHaveBeenCalledWith(snapshot));
  expect(screen.queryByRole("dialog")).toBeNull();
  rerender(<MyFacts snapshot={snapshot} onUpdate={onUpdate} flash={flash} />);
  expect(screen.queryByRole("button", { name: "删除 指数基金" })).toBeNull();
});

it("locks position actions while an execution is being edited", async () => {
  mount(recordedPosition());
  fireEvent.click(screen.getByRole("button", { name: "查看 指数基金" }));
  fireEvent.click(screen.getByRole("button", { name: "编辑交易" }));
  expect(screen.getByRole("button", { name: "更多持仓操作" })).toHaveProperty(
    "disabled",
    true,
  );
  expect(screen.getByRole("button", { name: "编辑资产" })).toHaveProperty(
    "disabled",
    true,
  );
  expect(portfolioApi.deleteHolding).not.toHaveBeenCalled();
});

it("keeps an uncertain deletion frozen and rechecks the original revision after a refresh", async () => {
  const confirm = vi.spyOn(window, "confirm").mockReturnValue(true);
  vi.mocked(portfolioApi.deleteHolding)
    .mockRejectedValueOnce(new FinancialRequestError())
    .mockResolvedValueOnce(snapshot);
  const { onUpdate, rerender, flash } = mount(recordedPosition());
  deleteAsset("指数基金");
  await screen.findByRole("button", { name: "核对删除结果" });
  expect(
    screen.getByRole("button", { name: "指数基金更多操作" }),
  ).toHaveProperty("disabled", true);
  expect(screen.getByRole("button", { name: "记录交易" })).toHaveProperty(
    "disabled",
    true,
  );
  rerender(
    <MyFacts
      snapshot={{
        ...recordedPosition(),
        holdingRevisions: { [investment.id]: "position-v2" },
      }}
      onUpdate={onUpdate}
      flash={flash}
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: "核对删除结果" }));
  await waitFor(() => expect(onUpdate).toHaveBeenCalledWith(snapshot));
  expect(confirm).toHaveBeenCalledTimes(1);
  expect(portfolioApi.deleteHolding).toHaveBeenNthCalledWith(
    2,
    investment.id,
    "position-v1",
  );
});

it("updates a deposit account balance with the form revision and preserves input on a conflict", async () => {
  const cash = {
    ...investment,
    id: "cash",
    name: "微信零钱",
    assetClass: "现金" as const,
    valuationDate: "",
  };
  vi.mocked(portfolioApi.updateHoldingAmount).mockRejectedValue(
    new Error("该资产已更新"),
  );
  const { onUpdate, flash, rerender } = mount({
    ...snapshot,
    holdings: [cash],
    holdingRevisions: { cash: "old" },
  });
  fireEvent.click(screen.getByRole("tab", { name: "存款与收支" }));
  editAsset("微信零钱");
  const input = screen.getByRole("spinbutton", { name: "当前金额 CNY" });
  fireEvent.change(input, { target: { value: "2000" } });
  rerender(
    <MyFacts
      snapshot={{
        ...snapshot,
        holdings: [{ ...cash, marketValue: 900 }],
        holdingRevisions: { cash: "new" },
      }}
      onUpdate={onUpdate}
      flash={flash}
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: "保存这笔资产" }));
  await screen.findByRole("alert");
  expect(portfolioApi.updateHoldingAmount).toHaveBeenCalledWith(
    "cash",
    "2000",
    "old",
    expect.any(String),
  );
  expect(screen.getByDisplayValue("2000")).toBeTruthy();
  expect(portfolioApi.updateHolding).not.toHaveBeenCalled();
});

it("keeps detailed inputs on failure and validates zero values, missing prices and total limits", async () => {
  const detailed = {
    ...investment,
    costPrice: 8,
    quantity: 100,
    currentPrice: 10,
    costBasis: 800,
  };
  vi.mocked(portfolioApi.updateHolding).mockRejectedValue(
    new Error("保存失败"),
  );
  mount({ ...snapshot, holdings: [detailed] });
  editAsset("指数基金");
  const price = screen.getByRole("spinbutton", { name: "当前价格 CNY" });
  const quantity = screen.getByRole("spinbutton", {
    name: "持仓数 份 / 股 / 单位",
  });
  const save = screen.getByRole("button", {
    name: "保存这笔资产",
  }) as HTMLButtonElement;
  for (const value of ["-1", "", "1000000000000000"]) {
    fireEvent.change(price, { target: { value } });
    expect(save.disabled).toBe(true);
    fireEvent.submit(save.closest("form")!);
    expect(portfolioApi.updateHolding).not.toHaveBeenCalled();
  }
  fireEvent.change(price, { target: { value: "0" } });
  fireEvent.change(quantity, { target: { value: "0" } });
  expect(save.disabled).toBe(false);
  fireEvent.click(save);
  await screen.findByRole("alert");
  expect((price as HTMLInputElement).value).toBe("0");
  expect((quantity as HTMLInputElement).value).toBe("0");
  expect(portfolioApi.updateHolding).toHaveBeenCalledWith(
    investment.id,
    expect.objectContaining({
      currentPrice: 0,
      quantity: 0,
      marketValue: 0,
      costBasis: 0,
    }),
  );
});

it("shows and saves the same total when returning from detailed prices to legacy amounts", async () => {
  vi.mocked(portfolioApi.updateHolding).mockResolvedValue(snapshot);
  mount({
    ...snapshot,
    holdings: [
      {
        ...investment,
        quantity: 100,
        costPrice: 8,
        currentPrice: 10,
        costBasis: 800,
      },
    ],
  });
  editAsset("指数基金");
  fireEvent.change(screen.getByRole("spinbutton", { name: "当前价格 CNY" }), {
    target: { value: "12" },
  });
  for (const name of [
    "成本价（选填） CNY",
    "持仓数 份 / 股 / 单位",
    "当前价格 CNY",
  ]) {
    fireEvent.change(screen.getByRole("spinbutton", { name }), {
      target: { value: "" },
    });
  }
  expect(
    (
      screen.getByRole("spinbutton", {
        name: "当前市值 CNY",
      }) as HTMLInputElement
    ).value,
  ).toBe("1200");
  fireEvent.click(screen.getByRole("button", { name: "保存这笔资产" }));
  await waitFor(() =>
    expect(portfolioApi.updateHolding).toHaveBeenCalledWith(
      investment.id,
      expect.objectContaining({
        marketValue: 1200,
        costBasis: 800,
        costPrice: null,
        quantity: null,
        currentPrice: null,
      }),
    ),
  );
});

it("shows old dates and reference prices without warning colors or global restrictions", () => {
  const data = structuredClone(snapshot);
  const h = {
    ...emptyHolding(),
    id: "old",
    name: "旧日期持仓",
    assetClass: "股票" as const,
    valuationDate: "2025-01-01",
    marketValue: 100,
    quantity: 10,
    currentPrice: 10,
  };
  data.holdings = [h];
  data.accounting!.holdings[h.id] = {
    marketValue: "100",
    costBasis: "0",
    quantity: "10",
    currentPrice: "10",
    costPrice: null,
    fxRate: "1",
    unrealizedProfit: null,
    settledProfit: null,
    priceStatus: "provisional",
    usable: true,
  };
  const { container } = render(
    <MyFacts snapshot={data} onUpdate={vi.fn()} flash={vi.fn()} />,
  );
  expect(screen.getByText("参考价")).toBeTruthy();
  expect(screen.getByTitle("2025-01-01 · 手工估值")).toBeTruthy();
  expect(
    container.querySelector(".badge-warning, .callout-warning"),
  ).toBeNull();
  expect(screen.queryByText(/项需要处理/)).toBeNull();
  expect(screen.queryByText("行动建议已暂停")).toBeNull();
});

it("locates an affected holding and offers its repair without warning on healthy rows", async () => {
  const data = structuredClone(snapshot);
  data.holdings = [
    { ...emptyHolding("USD"), id: "usd", name: "美元资产", marketValue: 100 },
    { ...emptyHolding(), id: "healthy", name: "正常资产", marketValue: 100 },
  ];
  data.valuationStatus.comparable = false;
  data.valuationStatus.issues = [
    {
      code: "missingFxRate",
      holdingIds: ["usd"],
      currency: "USD",
      message: "美元资产缺少 USD 汇率",
    },
  ];
  const { container } = render(
    <MyFacts snapshot={data} onUpdate={vi.fn()} flash={vi.fn()} />,
  );
  expect(screen.getByText("1 项需要处理")).toBeTruthy();
  expect(container.querySelectorAll(".badge-warning")).toHaveLength(1);
  expect(container.querySelector("#asset-healthy .badge-warning")).toBeNull();
  const search = screen.getByRole("searchbox");
  fireEvent.change(search, { target: { value: "正常资产" } });
  fireEvent.click(screen.getByText("1 项需要处理"));
  fireEvent.click(screen.getByRole("button", { name: "定位 美元资产" }));
  await waitFor(() => expect(document.activeElement?.id).toBe("asset-usd"));
  expect(search).toHaveProperty("value", "");
  fireEvent.click(screen.getByRole("button", { name: "补汇率" }));
  expect(screen.getByRole("dialog", { name: "补充 USD 汇率" })).toBeTruthy();
  await waitFor(() => expect(portfolioApi.getFxSettings).toHaveBeenCalled());
});

it("shows reconciliation only in the affected currency row, including other cash currencies", () => {
  const data = structuredClone(snapshot);
  data.holdings = [
    {
      ...emptyHolding("EUR"),
      id: "eur",
      name: "欧元存款",
      assetClass: "现金",
      marketValue: 100,
    },
  ];
  data.valuationStatus.issues = [
    {
      code: "cashNeedsReconciliation",
      holdingIds: ["eur"],
      currency: "EUR",
      message: "EUR 存款待核对",
    },
  ];
  render(<MyFacts snapshot={data} onUpdate={vi.fn()} flash={vi.fn()} />);
  expect(screen.queryByText("EUR 存款待核对")).toBeNull();
  fireEvent.click(screen.getByRole("tab", { name: "存款与收支" }));
  expect(screen.getAllByText("EUR 存款待核对")).toHaveLength(1);
  fireEvent.click(screen.getByRole("button", { name: "核对存款" }));
  expect(screen.getByRole("dialog", { name: "编辑 欧元存款" })).toBeTruthy();
});

it.each(["quarantinedTrades", "pendingCorporateAction"] as const)(
  "opens the repair controls directly for %s",
  async (code) => {
    const data = structuredClone(snapshot);
    data.holdings = [
      {
        ...emptyHolding(),
        id: "affected",
        name: "待处理证券",
        assetClass: "股票",
        marketValue: 100,
      },
    ];
    data.valuationStatus.issues = [
      {
        code,
        holdingIds: ["affected"],
        currency: "CNY",
        message: "该证券需要核对",
      },
    ];
    render(<MyFacts snapshot={data} onUpdate={vi.fn()} flash={vi.fn()} />);
    fireEvent.click(
      screen.getByRole("button", {
        name: code === "quarantinedTrades" ? "修复交易链" : "确认拆合股",
      }),
    );
    expect(screen.getByRole("dialog", { name: "待处理证券" })).toBeTruthy();
    expect(screen.getByRole("region", { name: "数据核对" })).toBeTruthy();
    await waitFor(() =>
      expect(portfolioApi.getFinancialHistory).toHaveBeenCalledWith("affected"),
    );
  },
);

it("opens the formatted export drawer from both holdings and savings tabs with PDF as default", () => {
  const data = structuredClone(snapshot);
  data.holdings = [
    {
      ...emptyHolding("CNY"),
      id: "fund-1",
      name: "红利基金",
      symbol: "510880.SS",
      assetClass: "基金",
      quantity: 100,
      marketValue: 300,
      costBasis: 250,
    },
    {
      ...emptyHolding("CNY"),
      id: "cash-1",
      name: "建设银行",
      assetClass: "现金",
      marketValue: 5000,
    },
  ];
  mount(data);
  fireEvent.click(screen.getByRole("button", { name: "导出资产" }));
  expect(screen.getByRole("dialog", { name: "导出资产清单" })).toBeTruthy();
  expect(screen.getByRole("button", { name: "导出 PDF" })).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "取消" }));

  fireEvent.click(screen.getByRole("tab", { name: "存款与收支" }));
  fireEvent.click(screen.getByRole("button", { name: "导出资产" }));
  const preview = screen.getByLabelText("导出内容预览");
  expect(preview.textContent).toContain("红利基金");
  expect(preview.textContent).toContain("建设银行");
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
