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
import App from "./App";
import * as portfolioApi from "./api/portfolio";
import * as settingsApi from "./api/settings";
import * as methodologyApi from "./api/methodology";
import * as researchApi from "./api/evidence";
import * as watchApi from "./api/watch";
import * as dailyReviewApi from "./api/dailyReview";
import * as activityApi from "./api/activity";
import emptySnapshot from "./test/emptySnapshot.json";
import { WebAccess } from "./features/account/WebAccess";
import { setWebToken, webToken } from "./lib/webSession";

vi.mock("./api/activity", () => ({
  recordActivity: vi.fn().mockResolvedValue({ ok: true }),
}));

vi.mock("./api/portfolio", async (original) => ({
  ...(await original<typeof import("./api/portfolio")>()),
  ensureDailyAssets: vi.fn().mockResolvedValue({
    timezone: "UTC",
    today: new Date().toISOString().slice(0, 10),
    records: [],
    nextBefore: null,
  }),
  getSnapshot: vi.fn(),
  getDailyAssets: vi.fn().mockResolvedValue({ records: [], nextBefore: null }),
  getFxSettings: vi.fn().mockResolvedValue({
    baseCurrency: "CNY",
    checkedAt: 0,
    requestedOn: "2026-10-13",
    quotes: [],
    manual: {},
    error: "",
  }),
}));
vi.mock("./api/watch", () => ({
  getDividendCalendar: vi.fn(() => new Promise(() => {})),
  getWatchBoard: vi.fn().mockResolvedValue({
    rows: [],
    weekly: [],
    weekStart: "2026-11-02",
    weekEnd: "2026-11-08",
    defaultRules: {
      minYieldBps: 500,
      daily: { reference: "lower", mode: "near", offsetBps: 200 },
      weekly: { reference: "middle", mode: "at_or_below", offsetBps: 0 },
    },
    rules: {
      minYieldBps: 500,
      daily: { reference: "lower", mode: "near", offsetBps: 200 },
      weekly: { reference: "middle", mode: "at_or_below", offsetBps: 0 },
    },
  }),
  getWatchCatalog: vi.fn().mockResolvedValue({
    canEdit: false,
    catalog: { industries: [] },
    rules: {
      minYieldBps: 500,
      daily: { reference: "lower", mode: "near", offsetBps: 200 },
      weekly: { reference: "middle", mode: "at_or_below", offsetBps: 0 },
    },
    rows: [],
  }),
}));
vi.mock("./api/settings", async (original) => ({
  ...(await original<typeof import("./api/settings")>()),
  getModelConfig: vi.fn(),
  getAnalysisSettings: vi.fn().mockResolvedValue({
    workflow: "council",
    webSearch: false,
    contextSelection: {
      includeProfile: true,
      includeHoldings: true,
      includeEvidence: true,
      includeMemory: true,
    },
  }),
}));
vi.mock("./api/analysis", async (original) => ({
  ...(await original<typeof import("./api/analysis")>()),
  getAnalysisHistory: vi.fn().mockResolvedValue([]),
}));
vi.mock("./api/dailyReview", async (original) => ({
  ...(await original<typeof import("./api/dailyReview")>()),
  getDailyReviewFeed: vi.fn().mockResolvedValue({
    settings: {
      enabled: true,
      scheduleTime: "07:30",
      scope: "holdingsAndWatch",
      webSearch: true,
    },
    timezone: "Asia/Shanghai",
    latestReviewDay: null,
    unreadCount: 0,
    runs: [],
    items: [],
    hasMore: false,
    nextBefore: null,
  }),
}));
vi.mock("./features/account/ServerData", async () => {
  const { AccountSettings } = await import("./features/account/WebAccess");
  return {
    ServerData: ({ onRestore }: { onRestore: () => Promise<void> }) => (
      <>
        <AccountSettings />
        <button onClick={() => void onRestore()}>测试恢复数据</button>
      </>
    ),
  };
});
beforeEach(() => {
  vi.clearAllMocks();
  vi.spyOn(window, "scrollTo").mockImplementation(() => {});
  window.location.hash = "settings";
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

it("opens exchange rates directly from my facts header instead of the sidebar", async () => {
  vi.spyOn(window, "scrollTo").mockImplementation(() => {});
  vi.mocked(portfolioApi.getSnapshot).mockResolvedValue(
    emptySnapshot as Awaited<ReturnType<typeof portfolioApi.getSnapshot>>,
  );
  vi.mocked(settingsApi.getModelConfig).mockRejectedValue(
    new Error("optional model unavailable"),
  );
  render(<App />);
  fireEvent.click(await screen.findByRole("button", { name: "我的情况" }));
  await screen.findByRole("heading", { name: "我的情况" });
  expect(
    document
      .querySelector("#main-navigation")
      ?.querySelector('[aria-label="查看汇率"]'),
  ).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "查看汇率" }));
  const rates = await screen.findByRole("region", { name: "汇率设置" });
  expect(rates.closest("main")).toBeNull();
});

it("switches accounts from the settings page", async () => {
  vi.spyOn(window, "scrollTo").mockImplementation(() => {});
  const fetcher = vi.fn().mockResolvedValue(new Response('{"ok":true}'));
  vi.stubGlobal("fetch", fetcher);
  setWebToken("account-b", undefined, { email: "b@example.test" });
  setWebToken("account-a", undefined, { email: "a@example.test" });
  vi.mocked(portfolioApi.getSnapshot).mockResolvedValue(
    {} as Awaited<ReturnType<typeof portfolioApi.getSnapshot>>,
  );
  vi.mocked(settingsApi.getModelConfig).mockResolvedValue({
    provider: "openai-responses",
    model: "test",
    baseUrl: "https://api.openai.com/v1",
    hasApiKey: false,
  });
  try {
    render(
      <WebAccess>
        <App />
      </WebAccess>,
    );
    fireEvent.click(await screen.findByRole("button", { name: "设置" }));
    fireEvent.click(await screen.findByRole("tab", { name: "账号与数据" }));
    const account = await screen.findByRole("region", { name: "账号" });
    expect(
      within(account).getByRole("button", { name: "退出账号" }),
    ).toBeTruthy();
    fireEvent.click(within(account).getByRole("button", { name: "切换账号" }));
    expect(
      within(account).getByRole("button", { name: "退出账号" }),
    ).toBeTruthy();
    fireEvent.click(
      within(account).getByRole("button", { name: "切换到 b@example.test" }),
    );
    await waitFor(() =>
      expect(portfolioApi.getSnapshot).toHaveBeenCalledTimes(2),
    );
    expect(
      screen.queryByRole("complementary", { name: "主导航" }),
    ).toBeTruthy();
    expect(webToken()).toBe("account-b");
    expect(fetcher).not.toHaveBeenCalled();
    fireEvent.click(await screen.findByRole("tab", { name: "账号与数据" }));
    const switchedAccount = await screen.findByRole("region", {
      name: "账号",
    });
    fireEvent.click(
      within(switchedAccount).getByRole("button", { name: "退出账号" }),
    );
    await screen.findByRole("button", { name: "登录" });
    expect(webToken()).toBeUndefined();
    expect(fetcher).toHaveBeenCalledTimes(1);
    expect(fetcher.mock.calls[0][1].headers.Authorization).toBe(
      "Bearer account-b",
    );
    expect(
      screen.getByRole("button", { name: "切换到 a@example.test" }),
    ).toBeTruthy();
  } finally {
    cleanup();
    vi.unstubAllGlobals();
    localStorage.clear();
    sessionStorage.clear();
  }
});

it.each([
  "dashboard",
  "foundation",
  "goals",
  "ledger",
  "calendar",
  "reference",
])("falls back to buy watch for the retired %s bookmark", async (bookmark) => {
  window.location.hash = bookmark;
  vi.mocked(portfolioApi.getSnapshot).mockResolvedValue(
    emptySnapshot as Awaited<ReturnType<typeof portfolioApi.getSnapshot>>,
  );
  vi.mocked(settingsApi.getModelConfig).mockRejectedValue(
    new Error("optional model unavailable"),
  );
  render(<App />);
  const questions = await screen.findByRole("button", { name: "买点观察" });
  expect(questions.getAttribute("aria-current")).toBe("page");
  expect(screen.queryByRole("button", { name: "分析看板" })).toBeNull();
});

it("keeps local application accessible when optional model configuration fails", async () => {
  vi.mocked(portfolioApi.getSnapshot).mockResolvedValue(
    {} as Awaited<ReturnType<typeof portfolioApi.getSnapshot>>,
  );
  vi.mocked(settingsApi.getModelConfig).mockRejectedValue(
    new Error("keychain unavailable"),
  );
  render(<App />);
  expect(
    await screen.findByRole("button", { name: "测试恢复数据" }),
  ).toBeTruthy();
  expect((await screen.findByRole("alert")).textContent).toContain(
    "资料与复盘不受影响",
  );
  expect(screen.queryByText("本地服务尚未就绪")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "测试恢复数据" }));
  await waitFor(() =>
    expect(portfolioApi.getSnapshot).toHaveBeenCalledTimes(2),
  );
});

it("keeps data transfer available in settings when the optional model cannot load", async () => {
  window.location.hash = "settings";
  vi.mocked(portfolioApi.getSnapshot).mockResolvedValue(
    emptySnapshot as Awaited<ReturnType<typeof portfolioApi.getSnapshot>>,
  );
  vi.mocked(settingsApi.getModelConfig).mockRejectedValue(
    new Error("model unavailable"),
  );
  render(<App />);
  expect(await screen.findByRole("heading", { name: "设置" })).toBeTruthy();
  expect(screen.getByRole("button", { name: "测试恢复数据" })).toBeTruthy();
});

it("offers retry when required local data fails to load", async () => {
  vi.mocked(portfolioApi.getSnapshot)
    .mockRejectedValueOnce(new Error("local unavailable"))
    .mockResolvedValue(
      {} as Awaited<ReturnType<typeof portfolioApi.getSnapshot>>,
    );
  vi.mocked(settingsApi.getModelConfig).mockRejectedValue(
    new Error("model unavailable"),
  );
  render(<App />);
  fireEvent.click(await screen.findByRole("button", { name: "重新连接" }));
  expect(
    await screen.findByRole("button", { name: "测试恢复数据" }),
  ).toBeTruthy();
});

it("opens on buy watch and preserves a question draft when returning from supporting pages", async () => {
  const confirm = vi.spyOn(window, "confirm").mockReturnValue(false);
  window.location.hash = "";
  vi.spyOn(window, "scrollTo").mockImplementation(() => {});
  vi.mocked(portfolioApi.getSnapshot).mockResolvedValue(
    emptySnapshot as Awaited<ReturnType<typeof portfolioApi.getSnapshot>>,
  );
  vi.mocked(settingsApi.getModelConfig).mockResolvedValue({
    provider: "openai-responses",
    model: "test",
    baseUrl: "",
    hasApiKey: true,
  });
  render(<App />);
  expect(await screen.findByRole("heading", { name: "买点观察" })).toBeTruthy();
  fireEvent.click(
    within(screen.getByRole("complementary", { name: "主导航" })).getByRole(
      "button",
      { name: "问答" },
    ),
  );
  expect(await screen.findByRole("heading", { name: "问答" })).toBeTruthy();
  fireEvent.change(screen.getByRole("textbox"), {
    target: { value: "暂存的问题" },
  });
  fireEvent.click(screen.getByRole("button", { name: "设置" }));
  await screen.findByRole("heading", { name: "设置" });
  expect(screen.queryByRole("textbox", { name: "输入问题" })).toBeNull();
  fireEvent.click(
    within(screen.getByRole("complementary", { name: "主导航" })).getByRole(
      "button",
      { name: "问答" },
    ),
  );
  expect(screen.getByDisplayValue("暂存的问题")).toBeTruthy();
  expect(confirm).not.toHaveBeenCalled();
});

it("shows streamlined primary navigation and hides steady-state sync button", async () => {
  vi.mocked(portfolioApi.getSnapshot).mockResolvedValue(
    {} as Awaited<ReturnType<typeof portfolioApi.getSnapshot>>,
  );
  vi.mocked(settingsApi.getModelConfig).mockResolvedValue({
    provider: "codex-bridge",
    model: "test",
    baseUrl: "codex://bridge",
    hasApiKey: true,
  });
  render(<App />);
  await screen.findAllByRole("button", { name: "问答" });
  expect(screen.getByRole("button", { name: "我的情况" })).toBeTruthy();
  expect(screen.getByRole("button", { name: "研究资料" })).toBeTruthy();
  expect(screen.getByRole("button", { name: "隐藏金额" })).toBeTruthy();
  expect(screen.queryByRole("button", { name: /等待同步|已同步/ })).toBeNull();
  for (const name of [
    "参考信息",
    "分红日历",
    "决策确认",
    "投资目标",
    "组合流水",
    "长期记忆",
  ])
    expect(screen.queryByRole("button", { name })).toBeNull();
});

it("responds to hash navigation without leaving the old page on screen", async () => {
  vi.mocked(portfolioApi.getSnapshot).mockResolvedValue(
    {} as Awaited<ReturnType<typeof portfolioApi.getSnapshot>>,
  );
  vi.mocked(settingsApi.getModelConfig).mockResolvedValue({
    provider: "openai-responses",
    baseUrl: "https://api.openai.com/v1",
    model: "test",
    hasApiKey: false,
  });
  render(<App />);
  await screen.findByRole("heading", { name: "设置" });
  window.location.hash = "advisor";
  fireEvent(window, new HashChangeEvent("hashchange"));
  await screen.findByRole("textbox", { name: "输入问题" });
  expect(screen.queryByRole("heading", { name: "设置" })).toBeNull();
});

it("opens the public dividend link as an editable research question", async () => {
  window.history.replaceState(null, "", "?dividend=600900");
  vi.mocked(portfolioApi.getSnapshot).mockResolvedValue(
    emptySnapshot as Awaited<ReturnType<typeof portfolioApi.getSnapshot>>,
  );
  vi.mocked(settingsApi.getModelConfig).mockResolvedValue({
    provider: "openai-responses",
    baseUrl: "https://api.openai.com/v1",
    model: "test",
    hasApiKey: false,
  });
  try {
    render(<App />);
    const question = (await screen.findByRole("textbox", {
      name: "输入问题",
    })) as HTMLTextAreaElement;
    await waitFor(() => expect(question.value).toContain("A 股 600900"));
    expect(window.location.search).toBe("");
    expect(window.location.hash).toBe("#advisor");
    fireEvent.change(question, { target: { value: "查最新的分红公告" } });
    expect(question.value).toBe("查最新的分红公告");
  } finally {
    window.history.replaceState(null, "", "/");
  }
});

it("closes the more-navigation sheet with Escape and restores focus without changing the page", async () => {
  vi.mocked(portfolioApi.getSnapshot).mockResolvedValue(
    {} as Awaited<ReturnType<typeof portfolioApi.getSnapshot>>,
  );
  vi.mocked(settingsApi.getModelConfig).mockResolvedValue({
    provider: "codex-bridge",
    model: "test",
    baseUrl: "codex://bridge",
    hasApiKey: true,
  });
  render(<App />);
  const trigger = await screen.findByRole("button", { name: "更多" });
  fireEvent.click(trigger);
  expect(
    document.querySelector("aside")?.classList.contains("mobile-open"),
  ).toBe(true);
  expect(document.querySelector("main")?.hasAttribute("inert")).toBe(true);
  await waitFor(() =>
    expect(document.activeElement).toBe(
      screen.getByRole("button", { name: "关闭导航" }),
    ),
  );
  fireEvent.keyDown(window, { key: "Escape" });
  expect(
    document.querySelector("aside")?.classList.contains("mobile-open"),
  ).toBe(false);
  expect(document.activeElement).toBe(trigger);
  expect(document.querySelector("main")?.hasAttribute("inert")).toBe(false);
  expect(screen.getByRole("heading", { name: "设置" })).toBeTruthy();
});

it("uses one mobile asset entry for both holdings and savings", async () => {
  vi.mocked(portfolioApi.getSnapshot).mockResolvedValue(
    emptySnapshot as Awaited<ReturnType<typeof portfolioApi.getSnapshot>>,
  );
  vi.mocked(settingsApi.getModelConfig).mockResolvedValue({
    provider: "openai-responses",
    model: "test",
    baseUrl: "",
    hasApiKey: false,
  });
  render(<App />);
  const tabs = await screen.findByRole("navigation", { name: "快捷导航" });
  const assets = within(tabs).getByRole("button", { name: "资产" });
  fireEvent.click(assets);
  await screen.findByRole("heading", { name: "我的情况" });
  expect(screen.getByRole("main", { name: "我的情况" })).toBe(
    document.activeElement,
  );
  expect(
    screen.getByRole("tab", { name: "投资持仓", selected: true }),
  ).toBeTruthy();
  fireEvent.click(screen.getByRole("tab", { name: "存款与收支" }));
  expect(
    screen.getByRole("tab", { name: "存款与收支", selected: true }),
  ).toBeTruthy();
  expect(assets.getAttribute("aria-current")).toBe("page");
  expect(window.location.hash).toBe("#facts");
});

it("opens standalone evidence and daily review pages and records activity", async () => {
  window.location.hash = "evidence";
  vi.spyOn(researchApi, "getResearchEvidence").mockResolvedValue([]);
  vi.spyOn(dailyReviewApi, "getDailyReviewFeed").mockResolvedValue({
    settings: {
      enabled: true,
      scheduleTime: "07:30",
      scope: "holdingsAndWatch",
      webSearch: true,
    },
    timezone: "Asia/Shanghai",
    latestReviewDay: null,
    unreadCount: 0,
    runs: [],
    items: [],
    hasMore: false,
    nextBefore: null,
  });
  vi.mocked(portfolioApi.getSnapshot).mockResolvedValue(
    emptySnapshot as Awaited<ReturnType<typeof portfolioApi.getSnapshot>>,
  );
  vi.mocked(settingsApi.getModelConfig).mockResolvedValue({
    provider: "openai-responses",
    model: "test",
    baseUrl: "",
    hasApiKey: false,
  });
  render(<App />);
  await screen.findByRole("heading", { name: "研究资料" });
  expect(await screen.findByRole("button", { name: "新增资料" })).toBeTruthy();
  await waitFor(() =>
    expect(activityApi.recordActivity).toHaveBeenLastCalledWith(
      "evidence",
      expect.anything(),
    ),
  );

  const sidebar = screen.getByRole("complementary", { name: "主导航" });
  fireEvent.click(within(sidebar).getByRole("button", { name: "每日复盘" }));
  expect(await screen.findByRole("heading", { name: "每日复盘" })).toBeTruthy();
  await waitFor(() =>
    expect(activityApi.recordActivity).toHaveBeenLastCalledWith(
      "review",
      expect.anything(),
    ),
  );
});

it.each([
  ["dailyReview", "每日复盘"],
  ["evidence", "研究资料"],
])(
  "opens %s directly from primary navigation with its own active state",
  async (view, label) => {
    window.location.hash = "facts";
    vi.spyOn(window, "scrollTo").mockImplementation(() => {});
    vi.spyOn(researchApi, "getResearchEvidence").mockResolvedValue([]);
    const push = vi.spyOn(window.history, "pushState");
    vi.mocked(portfolioApi.getSnapshot).mockResolvedValue(
      emptySnapshot as Awaited<ReturnType<typeof portfolioApi.getSnapshot>>,
    );
    vi.mocked(settingsApi.getModelConfig).mockResolvedValue({
      provider: "openai-responses",
      model: "test",
      baseUrl: "",
      hasApiKey: false,
    });
    render(<App />);
    await screen.findByRole("heading", { name: "我的情况" });
    const sidebar = screen.getByRole("complementary", { name: "主导航" });
    fireEvent.click(within(sidebar).getByRole("button", { name: label }));
    await screen.findByRole("heading", { name: label });
    expect(push).toHaveBeenCalledWith(null, "", `#${view}`);
    expect(
      within(sidebar)
        .getByRole("button", { name: label })
        .getAttribute("aria-current"),
    ).toBe("page");
    expect(
      within(sidebar)
        .getByRole("button", { name: "我的情况" })
        .hasAttribute("aria-current"),
    ).toBe(false);
    expect(document.querySelector(".sidebar button.active")?.textContent).toBe(
      label,
    );
  },
);

it("composes single-item source questions through the shell and consumes them before a data reload", async () => {
  vi.spyOn(window, "scrollTo").mockImplementation(() => {});
  const evidence = vi
    .spyOn(researchApi, "getResearchEvidence")
    .mockResolvedValue([
      {
        id: "source",
        assetName: "",
        title: "黄金储备变化",
        publisher: "用户",
        sourceUrl: "",
        sourceTier: "用户资料（待核实）",
        evidenceType: "user_source_text",
        stance: "背景",
        asOfDate: "",
        claim: "原文",
        notes: "",
        active: true,
        capturedAt: "2026-10-18T00:00:00Z",
      },
    ]);
  vi.mocked(portfolioApi.getSnapshot).mockResolvedValue(
    emptySnapshot as Awaited<ReturnType<typeof portfolioApi.getSnapshot>>,
  );
  vi.mocked(settingsApi.getModelConfig).mockResolvedValue({
    provider: "openai-responses",
    baseUrl: "https://api.openai.com/v1",
    model: "fixture",
    hasApiKey: false,
  });
  window.location.hash = "evidence";
  try {
    render(<App />);
    fireEvent.click(
      await screen.findByRole("button", { name: "黄金储备变化" }),
    );
    fireEvent.click(
      await screen.findByRole("button", { name: "基于此资料提问" }),
    );
    const question = await screen.findByRole("textbox", { name: "输入问题" });
    await waitFor(() =>
      expect((question as HTMLTextAreaElement).value).toContain("黄金储备变化"),
    );
    fireEvent.change(question, { target: { value: "继续编辑后的草稿" } });
    fireEvent.click(screen.getByRole("button", { name: "研究资料" }));
    fireEvent.click(
      within(screen.getByRole("complementary", { name: "主导航" })).getByRole(
        "button",
        { name: "问答" },
      ),
    );
    expect(
      (screen.getByRole("textbox", { name: "输入问题" }) as HTMLTextAreaElement)
        .value,
    ).toBe("继续编辑后的草稿");
    fireEvent.click(screen.getByRole("button", { name: "设置" }));
    fireEvent.click(await screen.findByRole("tab", { name: "账号与数据" }));
    fireEvent.click(
      await screen.findByRole("button", { name: "测试恢复数据" }),
    );
    await waitFor(() =>
      expect(portfolioApi.getSnapshot).toHaveBeenCalledTimes(2),
    );
    fireEvent.click(
      within(screen.getByRole("complementary", { name: "主导航" })).getByRole(
        "button",
        { name: "问答" },
      ),
    );
    await waitFor(() =>
      expect(
        (
          screen.getByRole("textbox", {
            name: "输入问题",
          }) as HTMLTextAreaElement
        ).value,
      ).toBe(""),
    );
  } finally {
    evidence.mockRestore();
  }
});

it("opens the investment methodology editor directly from the sidebar without a model", async () => {
  vi.spyOn(window, "scrollTo").mockImplementation(() => {});
  vi.mocked(portfolioApi.getSnapshot).mockResolvedValue(
    emptySnapshot as Awaited<ReturnType<typeof portfolioApi.getSnapshot>>,
  );
  vi.mocked(settingsApi.getModelConfig).mockRejectedValue(
    new Error("no model"),
  );
  const load = vi
    .spyOn(methodologyApi, "getInvestmentMethodology")
    .mockResolvedValue({
      prompt: "我的方法论",
      defaultPrompt: "范本",
      maxLength: 4000,
    });
  render(<App />);
  fireEvent.click(await screen.findByRole("button", { name: "投资方法论" }));
  expect(
    await screen.findByRole("heading", { name: "投资方法论" }),
  ).toBeTruthy();
  expect(
    ((await screen.findByLabelText("投资方法论正文")) as HTMLTextAreaElement)
      .value,
  ).toBe("我的方法论");
  expect(window.location.hash).toBe("#methodology");
  load.mockRestore();
});

async function editMethodologyDraft() {
  window.history.replaceState(null, "", "#methodology");
  vi.spyOn(window, "scrollTo").mockImplementation(() => {});
  vi.mocked(portfolioApi.getSnapshot).mockResolvedValue(
    emptySnapshot as Awaited<ReturnType<typeof portfolioApi.getSnapshot>>,
  );
  vi.mocked(settingsApi.getModelConfig).mockResolvedValue({
    provider: "openai-responses",
    baseUrl: "",
    model: "test-model",
    hasApiKey: true,
  });
  vi.spyOn(methodologyApi, "getInvestmentMethodology").mockResolvedValue({
    prompt: "已保存的方法论",
    defaultPrompt: "范本",
    maxLength: 4000,
  });
  render(<App />);
  const input = await screen.findByLabelText("投资方法论正文");
  fireEvent.change(input, { target: { value: "尚未保存的方法论草稿" } });
  return input;
}

it("keeps a methodology draft when sidebar navigation is declined, then discards it only after confirmation", async () => {
  const confirm = vi.spyOn(window, "confirm").mockReturnValue(false);
  const input = await editMethodologyDraft();
  fireEvent.click(screen.getByRole("button", { name: "买点观察" }));
  expect(confirm).toHaveBeenCalledTimes(1);
  expect(screen.getByLabelText("投资方法论正文")).toBe(input);
  expect((input as HTMLTextAreaElement).value).toBe("尚未保存的方法论草稿");
  expect(window.location.hash).toBe("#methodology");
  confirm.mockReturnValue(true);
  fireEvent.click(screen.getByRole("button", { name: "买点观察" }));
  await screen.findByRole("heading", { name: "买点观察" });
  expect(confirm).toHaveBeenCalledTimes(2);
  expect(window.location.hash).toBe("#watch");
});

it.each([false, true])(
  "handles paired history events once when discarding a draft is %s",
  async (accepted) => {
    const confirm = vi.spyOn(window, "confirm").mockReturnValue(accepted);
    await editMethodologyDraft();
    window.history.replaceState(null, "", "#settings");
    fireEvent(window, new PopStateEvent("popstate"));
    fireEvent(window, new HashChangeEvent("hashchange"));
    expect(confirm).toHaveBeenCalledTimes(1);
    expect(window.location.hash).toBe(accepted ? "#settings" : "#methodology");
    if (accepted) await screen.findByRole("heading", { name: "设置" });
    else expect(screen.getByDisplayValue("尚未保存的方法论草稿")).toBeTruthy();
  },
);

it("keeps the draft guard when selecting the current page again", async () => {
  const confirm = vi.spyOn(window, "confirm").mockReturnValue(false);
  await editMethodologyDraft();
  fireEvent.click(screen.getByRole("button", { name: "投资方法论" }));
  expect(confirm).not.toHaveBeenCalled();
  expect(screen.getByDisplayValue("尚未保存的方法论草稿")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "买点观察" }));
  expect(confirm).toHaveBeenCalledTimes(1);
  expect(screen.getByDisplayValue("尚未保存的方法论草稿")).toBeTruthy();
});

it("preserves the income draft guard when selecting the current mobile asset entry", async () => {
  const confirm = vi.spyOn(window, "confirm").mockReturnValue(false);
  vi.spyOn(window, "scrollTo").mockImplementation(() => {});
  window.history.replaceState(null, "", "#facts");
  vi.mocked(portfolioApi.getSnapshot).mockResolvedValue(
    emptySnapshot as Awaited<ReturnType<typeof portfolioApi.getSnapshot>>,
  );
  vi.mocked(settingsApi.getModelConfig).mockRejectedValue(
    new Error("no model"),
  );
  render(<App />);
  fireEvent.click(await screen.findByRole("tab", { name: "存款与收支" }));
  fireEvent.click(screen.getByText("收入、支出与风险档案"));
  fireEvent.change(screen.getByRole("spinbutton", { name: /月收入/ }), {
    target: { value: "12345" },
  });
  const mobile = screen.getByRole("navigation", { name: "快捷导航" });
  fireEvent.click(within(mobile).getByRole("button", { name: "资产" }));
  expect(confirm).not.toHaveBeenCalled();
  expect(
    (screen.getByRole("spinbutton", { name: /月收入/ }) as HTMLInputElement)
      .value,
  ).toBe("12345");
  fireEvent.click(screen.getByRole("button", { name: "投资方法论" }));
  expect(confirm).toHaveBeenCalledTimes(1);
  expect(screen.getByRole("heading", { name: "我的情况" })).toBeTruthy();
});

async function openTradeDraft() {
  window.history.replaceState(null, "", "#facts");
  vi.mocked(portfolioApi.getSnapshot).mockResolvedValue(
    emptySnapshot as Awaited<ReturnType<typeof portfolioApi.getSnapshot>>,
  );
  vi.mocked(settingsApi.getModelConfig).mockRejectedValue(
    new Error("no model"),
  );
  render(<App />);
  fireEvent.click(await screen.findByRole("button", { name: "记录交易" }));
  const input = screen.getByRole("textbox", { name: "证券名称" });
  fireEvent.change(input, { target: { value: "未保存的证券" } });
  return input;
}

function navigateToAdvisor() {
  window.history.replaceState(null, "", "#advisor");
  fireEvent(window, new PopStateEvent("popstate"));
}

it.each(["button", "form", "escape", "backdrop"])(
  "discards a trade draft through %s without prompting again on navigation",
  async (method) => {
    const confirm = vi.spyOn(window, "confirm").mockReturnValue(true);
    await openTradeDraft();
    const dismiss = () => {
      if (method === "button")
        fireEvent.click(screen.getByRole("button", { name: "关闭详情" }));
      else if (method === "form")
        fireEvent.click(screen.getByRole("button", { name: "关闭交易录入" }));
      else if (method === "escape")
        fireEvent.keyDown(window, { key: "Escape" });
      else fireEvent.click(document.querySelector(".drawer-backdrop")!);
    };
    dismiss();
    expect(confirm).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole("dialog", { name: "记录交易" })).toBeNull();
    fireEvent.click(
      within(screen.getByRole("complementary", { name: "主导航" })).getByRole(
        "button",
        { name: "问答" },
      ),
    );
    expect(window.location.hash).toBe("#advisor");
    expect(confirm).toHaveBeenCalledTimes(1);
  },
);

it("protects cancelled trade drafts and fresh input after reopening a discarded draft", async () => {
  const confirm = vi.spyOn(window, "confirm").mockReturnValue(false);
  const input = await openTradeDraft();
  fireEvent.click(screen.getByRole("button", { name: "关闭详情" }));
  expect(confirm).toHaveBeenCalledTimes(1);
  expect((input as HTMLInputElement).value).toBe("未保存的证券");
  navigateToAdvisor();
  expect(confirm).toHaveBeenCalledTimes(2);
  expect(window.location.hash).toBe("#facts");
  expect(screen.getByDisplayValue("未保存的证券")).toBe(input);

  confirm.mockReturnValue(true);
  fireEvent.click(screen.getByRole("button", { name: "关闭详情" }));
  fireEvent.click(screen.getByRole("button", { name: "记录交易" }));
  const fresh = screen.getByRole("textbox", { name: "证券名称" });
  expect((fresh as HTMLInputElement).value).toBe("");
  fireEvent.change(fresh, { target: { value: "重新录入的证券" } });
  confirm.mockClear().mockReturnValue(false);
  navigateToAdvisor();
  expect(confirm).toHaveBeenCalledTimes(1);
  expect(window.location.hash).toBe("#facts");
  expect(screen.getByDisplayValue("重新录入的证券")).toBe(fresh);
});

it("keeps a separate income draft protected after discarding a trade draft", async () => {
  const confirm = vi.spyOn(window, "confirm").mockReturnValue(true);
  await openTradeDraft();
  fireEvent.click(screen.getByRole("button", { name: "关闭详情" }));
  fireEvent.click(screen.getByRole("tab", { name: "存款与收支" }));
  fireEvent.click(screen.getByText("收入、支出与风险档案"));
  fireEvent.change(screen.getByRole("spinbutton", { name: /月收入/ }), {
    target: { value: "12345" },
  });
  fireEvent.click(screen.getByRole("tab", { name: "投资持仓" }));
  fireEvent.click(screen.getByRole("button", { name: "记录交易" }));
  fireEvent.change(screen.getByRole("textbox", { name: "证券名称" }), {
    target: { value: "另一份交易草稿" },
  });
  fireEvent.click(screen.getByRole("button", { name: "关闭详情" }));
  confirm.mockClear().mockReturnValue(false);
  navigateToAdvisor();
  expect(confirm).toHaveBeenCalledTimes(1);
  expect(window.location.hash).toBe("#facts");
  fireEvent.click(screen.getByRole("tab", { name: "存款与收支" }));
  fireEvent.click(screen.getByText("收入、支出与风险档案"));
  expect(
    (screen.getByRole("spinbutton", { name: /月收入/ }) as HTMLInputElement)
      .value,
  ).toBe("12345");
});

it("does not treat buy-watch search and sort changes as unsaved input", async () => {
  const confirm = vi.spyOn(window, "confirm").mockReturnValue(false);
  vi.spyOn(window, "scrollTo").mockImplementation(() => {});
  window.history.replaceState(null, "", "#watch");
  vi.mocked(portfolioApi.getSnapshot).mockResolvedValue(
    emptySnapshot as Awaited<ReturnType<typeof portfolioApi.getSnapshot>>,
  );
  vi.mocked(settingsApi.getModelConfig).mockRejectedValue(
    new Error("no model"),
  );
  const emptyBoard = await watchApi.getWatchBoard();
  vi.mocked(watchApi.getWatchBoard).mockResolvedValueOnce({
    ...emptyBoard,
    rows: [
      {
        entry: {
          symbol: "600036.SS",
          name: "招商银行",
          thesis: "长期持有",
          createdAt: "2026-11-01T00:00:00Z",
          pinned: false,
        },
        latest: null,
        checkedAt: null,
        refreshFailed: false,
        alert: false,
        dividendPrices: [],
      },
    ],
  });
  render(<App />);
  fireEvent.change(
    await screen.findByRole("textbox", { name: "搜索观察公司" }),
    { target: { value: "招商" } },
  );
  fireEvent.change(screen.getByRole("combobox", { name: "观察排序" }), {
    target: { value: "name" },
  });
  fireEvent.click(screen.getByRole("button", { name: "投资方法论" }));
  expect(confirm).not.toHaveBeenCalled();
  await screen.findByRole("heading", { name: "投资方法论" });
});

it("clears the unsaved draft guard after saving financial profile", async () => {
  const confirm = vi.spyOn(window, "confirm").mockReturnValue(false);
  vi.spyOn(window, "scrollTo").mockImplementation(() => {});
  window.history.replaceState(null, "", "#facts");
  vi.mocked(portfolioApi.getSnapshot).mockResolvedValue(
    emptySnapshot as Awaited<ReturnType<typeof portfolioApi.getSnapshot>>,
  );
  vi.spyOn(portfolioApi, "saveProfile").mockResolvedValue(
    emptySnapshot as Awaited<ReturnType<typeof portfolioApi.saveProfile>>,
  );
  vi.mocked(settingsApi.getModelConfig).mockRejectedValue(
    new Error("no model"),
  );
  render(<App />);
  fireEvent.click(await screen.findByRole("tab", { name: "存款与收支" }));
  fireEvent.click(screen.getByText("收入、支出与风险档案"));
  fireEvent.change(screen.getByRole("spinbutton", { name: /月收入/ }), {
    target: { value: "12345" },
  });
  fireEvent.click(screen.getByRole("button", { name: "保存收支" }));
  await waitFor(() => expect(portfolioApi.saveProfile).toHaveBeenCalled());
  fireEvent.click(screen.getByRole("button", { name: "投资方法论" }));
  expect(confirm).not.toHaveBeenCalled();
  await screen.findByRole("heading", { name: "投资方法论" });
});

it("keeps core views mounted across switches without refetching portfolio, watch, or daily review data", async () => {
  window.location.hash = "watch";
  setWebToken("keepalive-token", undefined, { email: "perf@example.test" });
  vi.spyOn(window, "scrollTo").mockImplementation(() => {});
  vi.mocked(portfolioApi.getSnapshot).mockResolvedValue(
    emptySnapshot as Awaited<ReturnType<typeof portfolioApi.getSnapshot>>,
  );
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
    render(<App />);
    await screen.findByRole("heading", { name: "买点观察" });
    await waitFor(() =>
      expect(watchApi.getWatchBoard).toHaveBeenCalledTimes(1),
    );
    await waitFor(() =>
      expect(watchApi.getWatchCatalog).toHaveBeenCalledTimes(1),
    );

    const sidebar = screen.getByRole("complementary", { name: "主导航" });
    fireEvent.click(within(sidebar).getByRole("button", { name: "我的情况" }));
    await screen.findByRole("heading", { name: "我的情况" });
    await waitFor(() => expect(getAllocation).toHaveBeenCalledTimes(1));
    await waitFor(() => expect(getDividendIncome).toHaveBeenCalledTimes(1));
    await waitFor(() =>
      expect(portfolioApi.getDailyAssets).toHaveBeenCalledTimes(1),
    );

    fireEvent.click(within(sidebar).getByRole("button", { name: "每日复盘" }));
    await screen.findByRole("heading", { name: "每日复盘" });
    await waitFor(() =>
      expect(dailyReviewApi.getDailyReviewFeed).toHaveBeenCalledTimes(1),
    );

    // Switching back and forth across kept-alive views must not re-fire cold requests.
    fireEvent.click(within(sidebar).getByRole("button", { name: "买点观察" }));
    expect(screen.getByRole("heading", { name: "买点观察" })).toBeTruthy();
    fireEvent.click(within(sidebar).getByRole("button", { name: "我的情况" }));
    expect(screen.getByRole("heading", { name: "我的情况" })).toBeTruthy();
    fireEvent.click(within(sidebar).getByRole("button", { name: "每日复盘" }));
    expect(screen.getByRole("heading", { name: "每日复盘" })).toBeTruthy();

    expect(watchApi.getWatchBoard).toHaveBeenCalledTimes(1);
    expect(watchApi.getWatchCatalog).toHaveBeenCalledTimes(1);
    expect(getAllocation).toHaveBeenCalledTimes(1);
    expect(getDividendIncome).toHaveBeenCalledTimes(1);
    expect(portfolioApi.getDailyAssets).toHaveBeenCalledTimes(1);
    expect(dailyReviewApi.getDailyReviewFeed).toHaveBeenCalledTimes(1);
  } finally {
    cleanup();
    setWebToken();
    localStorage.clear();
    sessionStorage.clear();
  }
});
