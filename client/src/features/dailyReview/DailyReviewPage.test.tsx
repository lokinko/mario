// @vitest-environment jsdom
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import * as api from "../../api/dailyReview";
import { SERVER_DATA_UPDATED } from "../../lib/syncEvents";
import { setWebToken } from "../../lib/webSession";
import * as F from "../../test/fixtures";
import type { DailyReviewFeedResponse } from "../../types/ai";
import { DailyReviewPage } from "./DailyReviewPage";
vi.mock("../../api/dailyReview", () => ({
  getDailyReviewFeed: vi.fn(),
  saveDailyReviewSettings: vi.fn(),
  runDailyReviewNow: vi.fn(),
  markDailyReviewRead: vi.fn(),
}));
const snap = F.mkSnapshot({
  holdings: [
    F.mkHolding({
      symbol: "600519.SS",
      name: "贵州茅台",
      marketValue: 150000,
      costBasis: 140000,
      targetPct: 20,
    }),
  ],
});
const base = {
  runId: "run-1",
  reviewDay: "2026-11-20",
  symbol: "600519.SS",
  assetName: "贵州茅台",
  metrics: [],
  sources: [],
  readAt: null,
};
const sampleFeed: DailyReviewFeedResponse = {
  ...F.emptyFeed,
  latestReviewDay: "2026-11-20",
  unreadCount: 2,
  hasMore: false,
  nextBefore: null,
  runs: [
    {
      id: "run-1",
      reviewDay: "2026-11-20",
      trigger: "scheduled",
      status: "completed",
      aiStatus: "completed",
      aiModel: "gpt-5.4",
      degradedReason: null,
      itemCount: 2,
      announcementCount: 1,
      createdAt: "2026-11-21T00:00:00Z",
    },
  ],
  items: [
    {
      ...base,
      id: "filing:1",
      kind: "officialAnnouncement",
      origin: "officialFiling",
      importance: "high",
      title: "贵州茅台：中期分红公告",
      summary: "分红派息公告",
      body: "公告全文见链接",
      sources: [
        {
          label: "中期分红公告",
          url: "https://static.cninfo.com.cn/finalpage/1.PDF",
          publisher: "巨潮资讯网",
          publishedOn: "2026-11-20",
        },
      ],
      tags: ["持仓标的"],
      askPrompt: "请解读贵州茅台分红公告。",
      createdAt: "2026-11-20T10:30:00Z",
    },
    {
      ...base,
      id: "ai:1",
      kind: "aiInsight",
      origin: "aiReview",
      importance: "medium",
      title: "昨日组合复盘",
      summary: "仓位稳健",
      body: "回撤有限",
      metrics: [
        {
          label: "单日变动",
          value: "+1.25%",
          tone: "positive",
          sensitive: false,
        },
      ],
      tags: ["AI复盘"],
      askPrompt: "评估仓位。",
      createdAt: "2026-11-21T00:00:00Z",
    },
  ],
};
beforeEach(() => {
  vi.clearAllMocks();
  vi.mocked(api.getDailyReviewFeed).mockResolvedValue(sampleFeed);
});
afterEach(() => {
  F.cleanup();
});
it("renders feed, filters announcements, marks read, asks AI, and saves schedule settings", async () => {
  const onAsk = vi.fn();
  const next = {
    enabled: true,
    scheduleTime: "08:00",
    scope: "holdingsOnly" as const,
    webSearch: true,
  };
  vi.mocked(api.markDailyReviewRead).mockResolvedValue({
    ok: true,
    unreadCount: 1,
  });
  vi.mocked(api.saveDailyReviewSettings).mockResolvedValue(next);
  F.render(
    <DailyReviewPage
      snapshot={snap}
      onAsk={onAsk}
      onOpenSettings={vi.fn()}
      flash={vi.fn()}
    />,
  );
  expect(await F.screen.findByText("贵州茅台：中期分红公告")).toBeTruthy();
  expect(
    (F.screen.getByRole("link", { name: /巨潮资讯网/ }) as HTMLAnchorElement)
      .href,
  ).toBe("https://static.cninfo.com.cn/finalpage/1.PDF");
  F.click("官方公告");
  expect(F.screen.queryByText("昨日组合复盘")).toBeNull();
  F.click("已读");
  await F.waitFor(() =>
    expect(api.markDailyReviewRead).toHaveBeenCalledWith({ id: "filing:1" }),
  );
  F.click("问 AI 深聊");
  expect(onAsk).toHaveBeenCalledWith("请解读贵州茅台分红公告。");
  F.click("复盘设置");
  F.fill(F.screen.getByDisplayValue("07:30"), "08:00");
  F.fill(F.screen.getByDisplayValue("当前持仓 + 个人自选"), "holdingsOnly");
  F.click("保存设置");
  await F.waitFor(() =>
    expect(api.saveDailyReviewSettings).toHaveBeenCalledWith(next),
  );
});
it("paginates initial feed cards to 20 and serves cached feed across remounts until invalidated", async () => {
  const manyItems = Array.from({ length: 25 }, (_, idx) => ({
    ...sampleFeed.items[0],
    id: `item-${idx}`,
    title: `复盘动态 ${idx + 1}`,
    createdAt: `2026-11-20T${String(23 - Math.floor(idx / 2)).padStart(2, "0")}:${idx % 2 === 0 ? "30" : "00"}:00Z`,
  }));
  vi.mocked(api.getDailyReviewFeed).mockResolvedValue({
    ...sampleFeed,
    items: manyItems,
  });
  setWebToken("daily-review-cache-token");
  try {
    const first = F.render(
      <DailyReviewPage
        snapshot={snap}
        onAsk={vi.fn()}
        onOpenSettings={vi.fn()}
        flash={vi.fn()}
      />,
    );
    expect(await F.screen.findByText("复盘动态 1")).toBeTruthy();
    expect(F.screen.queryByText("复盘动态 25")).toBeNull();
    F.click("加载更多（剩余 5 条）");
    expect(F.screen.getByText("复盘动态 25")).toBeTruthy();
    expect(api.getDailyReviewFeed).toHaveBeenCalledTimes(1);
    first.unmount();
    F.render(
      <DailyReviewPage
        snapshot={snap}
        onAsk={vi.fn()}
        onOpenSettings={vi.fn()}
        flash={vi.fn()}
      />,
    );
    expect(F.screen.getByText("复盘动态 1")).toBeTruthy();
    expect(api.getDailyReviewFeed).toHaveBeenCalledTimes(1);
    window.dispatchEvent(new Event(SERVER_DATA_UPDATED));
    await F.waitFor(() =>
      expect(api.getDailyReviewFeed).toHaveBeenCalledTimes(2),
    );
  } finally {
    F.cleanup();
    setWebToken();
    localStorage.clear();
    sessionStorage.clear();
  }
});
it("uses compact selects for symbols and multi-day filters, hides redundant controls, and resets filtered empty state", async () => {
  F.render(
    <DailyReviewPage
      snapshot={snap}
      onAsk={vi.fn()}
      onOpenSettings={vi.fn()}
      flash={vi.fn()}
    />,
  );
  await F.screen.findByText("贵州茅台：中期分红公告");
  expect(
    F.screen.queryByRole("combobox", { name: "按复盘日期筛选" }),
  ).toBeNull();
  expect(F.screen.queryByRole("button", { name: "全部标的" })).toBeNull();
  expect(
    (
      F.screen.getByRole("combobox", {
        name: "按标的筛选",
      }) as HTMLSelectElement
    ).value,
  ).toBe("");
  F.click("持仓变动");
  expect(F.screen.getByText("当前筛选条件下没有动态")).toBeTruthy();
  F.fireEvent.click(F.screen.getAllByRole("button", { name: "重置筛选" })[0]);
  expect(F.screen.getByText("贵州茅台：中期分红公告")).toBeTruthy();
  F.cleanup();
  vi.mocked(api.getDailyReviewFeed).mockResolvedValueOnce({
    ...sampleFeed,
    items: [
      sampleFeed.items[0],
      {
        ...sampleFeed.items[1],
        id: "ai:2026-11-19:0",
        reviewDay: "2026-11-19",
        symbol: "601398.SS",
        assetName: "工商银行",
      },
    ],
  });
  F.render(
    <DailyReviewPage
      snapshot={snap}
      onAsk={vi.fn()}
      onOpenSettings={vi.fn()}
      flash={vi.fn()}
    />,
  );
  await F.screen.findByText("贵州茅台：中期分红公告");
  F.fireEvent.change(
    F.screen.getByRole("combobox", { name: "按复盘日期筛选" }),
    { target: { value: "2026-11-19" } },
  );
  expect(F.screen.queryByText("贵州茅台：中期分红公告")).toBeNull();
  expect(F.screen.getByText("昨日组合复盘")).toBeTruthy();
  F.fireEvent.change(F.screen.getByRole("combobox", { name: "按标的筛选" }), {
    target: { value: "600519.SS" },
  });
  expect(F.screen.getByText("当前筛选条件下没有动态")).toBeTruthy();
});
it("hides the filter toolbar when there are no feed items yet", async () => {
  vi.mocked(api.getDailyReviewFeed).mockResolvedValueOnce({
    ...sampleFeed,
    unreadCount: 0,
    runs: [],
    items: [],
  });
  F.render(
    <DailyReviewPage
      snapshot={snap}
      onAsk={vi.fn()}
      onOpenSettings={vi.fn()}
      flash={vi.fn()}
    />,
  );
  await F.screen.findByText("还没有每日复盘动态");
  expect(F.screen.queryByRole("group", { name: "动态类型筛选" })).toBeNull();
  expect(F.screen.queryByRole("combobox", { name: "按标的筛选" })).toBeNull();
});
