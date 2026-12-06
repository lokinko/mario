// @vitest-environment jsdom
import { beforeEach, expect, it, vi } from "vitest";
import App from "./App";
import * as activityApi from "./api/activity";
import * as dailyReviewApi from "./api/dailyReview";
import * as researchApi from "./api/evidence";
import * as portfolioApi from "./api/portfolio";
import * as settingsApi from "./api/settings";
import * as watchApi from "./api/watch";
import { setWebToken } from "./lib/webSession";
import * as F from "./test/fixtures";
vi.mock("./api/activity", () => ({
  recordActivity: vi.fn().mockResolvedValue({ ok: true }),
}));
vi.mock("./api/portfolio", async (orig) => {
  const { emptyPortfolio: p } = await import("./test/fixtures");
  return {
    ...(await orig<typeof import("./api/portfolio")>()),
    ensureDailyAssets: vi.fn().mockResolvedValue({
      ...p.daily,
      today: new Date().toISOString().slice(0, 10),
    }),
    getSnapshot: vi.fn(),
    getDailyAssets: vi.fn().mockResolvedValue(p.daily),
    getDividendIncome: vi.fn().mockResolvedValue(p.dividend),
    getAllocation: vi.fn().mockResolvedValue(p.allocation),
    getFxSettings: vi.fn().mockResolvedValue(p.fx),
  };
});
vi.mock("./api/watch", () => ({
  getDividendCalendar: vi
    .fn()
    .mockResolvedValue({ month: "2026-11", events: [] }),
  getWatchBoard: vi.fn(),
  getWatchCatalog: vi.fn(),
}));
vi.mock("./api/settings", () => ({
  getModelConfig: vi.fn(),
  getAnalysisSettings: vi.fn(),
}));
vi.mock("./api/methodology", () => ({
  getInvestmentMethodology: vi.fn().mockResolvedValue({
    prompt: "长期持有",
    defaultPrompt: "默认",
    isDefault: false,
  }),
  saveInvestmentMethodology: vi.fn().mockResolvedValue({
    prompt: "新原则",
    defaultPrompt: "默认",
    isDefault: false,
  }),
}));
vi.mock("./api/evidence", () => ({
  getResearchEvidence: vi.fn().mockResolvedValue([]),
}));
vi.mock("./api/dailyReview", async () => ({
  getDailyReviewFeed: vi
    .fn()
    .mockResolvedValue((await import("./test/fixtures")).emptyFeed),
}));
vi.mock("./api/analysis", () => ({
  getAnalysisHistory: vi.fn().mockResolvedValue([]),
}));
beforeEach(() => {
  window.history.replaceState(null, "", "/");
  vi.mocked(portfolioApi.getSnapshot).mockResolvedValue(F.mkSnapshot());
  vi.mocked(settingsApi.getModelConfig).mockResolvedValue(F.mkModel());
  vi.mocked(settingsApi.getAnalysisSettings).mockResolvedValue(
    F.analysisSettings,
  );
  vi.mocked(watchApi.getWatchBoard).mockResolvedValue(F.mkWatchBoard());
  vi.mocked(watchApi.getWatchCatalog).mockResolvedValue(
    F.emptyCatalog() as never,
  );
});
it("keeps visited views alive across navigation without refetching, and protects unsaved drafts", async () => {
  const confirm = vi.spyOn(window, "confirm").mockReturnValue(false);
  F.render(<App />);
  await F.waitFor(() =>
    expect(watchApi.getWatchBoard).toHaveBeenCalledTimes(1),
  );
  F.click("我的情况");
  expect(await F.screen.findByRole("tab", { name: "投资持仓" })).toBeTruthy();
  F.click("买点观察");
  expect(watchApi.getWatchBoard).toHaveBeenCalledTimes(1);
  F.click("投资方法论");
  F.fill(await F.screen.findByRole("textbox"), "未保存修改");
  F.click("我的情况");
  expect(confirm).toHaveBeenCalled();
  expect(window.location.hash).toBe("#methodology");
  confirm.mockReturnValue(true);
  F.click("我的情况");
  expect(window.location.hash).toBe("#facts");
});
it("opens daily review, evidence, settings fallback when model fails, and dividend question links", async () => {
  vi.mocked(settingsApi.getModelConfig).mockRejectedValueOnce(
    new Error("model offline"),
  );
  window.history.replaceState(null, "", "/?dividendQuestion=600900");
  F.render(<App />);
  await F.waitFor(() => expect(activityApi.recordActivity).toHaveBeenCalled());
  F.click("每日复盘");
  await F.waitFor(() =>
    expect(dailyReviewApi.getDailyReviewFeed).toHaveBeenCalled(),
  );
  F.click("研究资料");
  await F.waitFor(() =>
    expect(researchApi.getResearchEvidence).toHaveBeenCalled(),
  );
  F.click("设置");
  expect(await F.screen.findByRole("tab", { name: "账号与数据" })).toBeTruthy();
});
it("offers retry when startup snapshot fails and falls back to watch for unknown hash", async () => {
  window.history.replaceState(null, "", "/#unknown-old-route");
  vi.mocked(portfolioApi.getSnapshot).mockRejectedValueOnce(
    new Error("offline"),
  );
  F.render(<App />);
  expect(await F.screen.findByText("服务暂不可用")).toBeTruthy();
  vi.mocked(portfolioApi.getSnapshot).mockResolvedValueOnce(F.mkSnapshot());
  F.click("重新连接");
  await F.waitFor(() => expect(F.screen.getByLabelText("主导航")).toBeTruthy());
});

it("keeps core views mounted across switches without refetching portfolio, watch, or daily review data", async () => {
  window.location.hash = "watch";
  setWebToken("keepalive-token", undefined, { email: "perf@example.test" });
  vi.spyOn(window, "scrollTo").mockImplementation(() => {});
  vi.mocked(portfolioApi.getSnapshot).mockResolvedValue(F.mkSnapshot());
  vi.mocked(settingsApi.getModelConfig).mockResolvedValue({
    provider: "openai-responses",
    baseUrl: "https://api.openai.com/v1",
    model: "test",
    hasApiKey: true,
  });
  const getAllocation = vi
    .spyOn(portfolioApi, "getAllocation")
    .mockResolvedValue({
      baseCurrency: "CNY",
      byClass: [],
      byIndustry: [],
      missing: 0,
    });
  const getDividendIncome = vi
    .spyOn(portfolioApi, "getDividendIncome")
    .mockResolvedValue({
      baseCurrency: "CNY",
      since: "2025-11-16",
      value: "0",
      assetsPct: null,
      missing: [],
    });
  try {
    F.render(<App />);
    await F.screen.findByRole("heading", { name: "买点观察" });
    await F.waitFor(() =>
      expect(watchApi.getWatchBoard).toHaveBeenCalledTimes(1),
    );
    await F.waitFor(() =>
      expect(watchApi.getWatchCatalog).toHaveBeenCalledTimes(1),
    );

    const sidebar = F.screen.getByRole("complementary", { name: "主导航" });
    F.fireEvent.click(
      F.within(sidebar).getByRole("button", { name: "我的情况" }),
    );
    await F.screen.findByRole("heading", { name: "我的情况" });
    await F.waitFor(() => expect(getAllocation).toHaveBeenCalledTimes(1));
    await F.waitFor(() => expect(getDividendIncome).toHaveBeenCalledTimes(1));
    await F.waitFor(() =>
      expect(portfolioApi.getDailyAssets).toHaveBeenCalledTimes(1),
    );

    F.fireEvent.click(
      F.within(sidebar).getByRole("button", { name: "每日复盘" }),
    );
    await F.screen.findByRole("heading", { name: "每日复盘" });
    await F.waitFor(() =>
      expect(dailyReviewApi.getDailyReviewFeed).toHaveBeenCalledTimes(1),
    );

    // Switching back and forth across kept-alive views must not re-fire cold requests.
    F.fireEvent.click(
      F.within(sidebar).getByRole("button", { name: "买点观察" }),
    );
    expect(F.screen.getByRole("heading", { name: "买点观察" })).toBeTruthy();
    F.fireEvent.click(
      F.within(sidebar).getByRole("button", { name: "我的情况" }),
    );
    expect(F.screen.getByRole("heading", { name: "我的情况" })).toBeTruthy();
    F.fireEvent.click(
      F.within(sidebar).getByRole("button", { name: "每日复盘" }),
    );
    expect(F.screen.getByRole("heading", { name: "每日复盘" })).toBeTruthy();

    expect(watchApi.getWatchBoard).toHaveBeenCalledTimes(1);
    expect(watchApi.getWatchCatalog).toHaveBeenCalledTimes(1);
    expect(getAllocation).toHaveBeenCalledTimes(1);
    expect(getDividendIncome).toHaveBeenCalledTimes(1);
    expect(portfolioApi.getDailyAssets).toHaveBeenCalledTimes(1);
    expect(dailyReviewApi.getDailyReviewFeed).toHaveBeenCalledTimes(1);
  } finally {
    F.cleanup();
    setWebToken();
    localStorage.clear();
    sessionStorage.clear();
  }
});
