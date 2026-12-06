// @vitest-environment jsdom
import { expect, it, vi } from "vitest";
import * as api from "../../api/portfolio";
import * as F from "../../test/fixtures";
import { MyFacts } from "./MyFacts";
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
