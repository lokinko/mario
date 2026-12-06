// @vitest-environment jsdom
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { DailyReviewPage } from "./DailyReviewPage";
import * as dailyReviewApi from "../../api/dailyReview";
import { setWebToken } from "../../lib/webSession";
import { SERVER_DATA_UPDATED } from "../../lib/syncEvents";
import type { DailyReviewFeedResponse } from "../../types/ai";
import type { Snapshot } from "../../types/user";

vi.mock("../../api/dailyReview", () => ({
  getDailyReviewFeed: vi.fn(),
  saveDailyReviewSettings: vi.fn(),
  runDailyReviewNow: vi.fn(),
  markDailyReviewRead: vi.fn(),
}));

const sampleSnapshot = {
  holdings: [
    {
      id: "h1",
      symbol: "600519.SS",
      name: "贵州茅台",
      assetClass: "股票",
      marketValue: 150000,
      costBasis: 140000,
      targetPct: 20,
      currency: "CNY",
    },
  ],
} as Snapshot;

const sampleFeed: DailyReviewFeedResponse = {
  settings: {
    enabled: true,
    scheduleTime: "07:30",
    scope: "holdingsAndWatch",
    webSearch: true,
  },
  timezone: "Asia/Shanghai",
  latestReviewDay: "2026-11-20",
  unreadCount: 2,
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
      id: "filing:2026-11-20:cninfo:1",
      runId: "run-1",
      reviewDay: "2026-11-20",
      kind: "officialAnnouncement",
      origin: "officialFiling",
      importance: "high",
      title: "贵州茅台：关于2026年中期利润分配方案的公告",
      summary: "持仓标的 贵州茅台（600519.SS）通过巨潮资讯网发布分红派息公告。",
      body: "持仓标的 贵州茅台（600519.SS）通过巨潮资讯网发布分红派息公告。\n公告全文见官方披露链接。",
      symbol: "600519.SS",
      assetName: "贵州茅台",
      metrics: [],
      sources: [
        {
          label: "关于2026年中期利润分配方案的公告",
          url: "https://static.cninfo.com.cn/finalpage/1.PDF",
          publisher: "巨潮资讯网",
          publishedOn: "2026-11-20",
        },
      ],
      tags: ["持仓标的", "分红派息"],
      askPrompt: "请解读贵州茅台最新中期分红公告。",
      readAt: null,
      createdAt: "2026-11-20T10:30:00Z",
    },
    {
      id: "ai:2026-11-20:0",
      runId: "run-1",
      reviewDay: "2026-11-20",
      kind: "aiInsight",
      origin: "aiReview",
      importance: "medium",
      title: "昨日组合复盘：白酒仓位保持稳健",
      summary: "持仓结构符合红利与安全边际纪律。",
      body: "昨日整体组合回撤有限，重点关注中期分红兑现节奏。",
      symbol: "600519.SS",
      assetName: "贵州茅台",
      metrics: [
        {
          label: "单日变动",
          value: "+1.25%",
          tone: "positive",
          sensitive: false,
        },
      ],
      sources: [],
      tags: ["AI复盘"],
      askPrompt: "请结合持仓评估当前仓位。",
      readAt: null,
      createdAt: "2026-11-21T00:00:00Z",
    },
  ],
  hasMore: false,
  nextBefore: null,
};

beforeEach(() => {
  vi.mocked(dailyReviewApi.getDailyReviewFeed).mockResolvedValue(sampleFeed);
});

afterEach(() => {
  cleanup();
  vi.resetAllMocks();
});

it("renders the microblog feed with official CNINFO links, supports filtering, mark-read, and ask AI", async () => {
  const onAsk = vi.fn();
  const flash = vi.fn();
  vi.mocked(dailyReviewApi.markDailyReviewRead).mockResolvedValue({
    ok: true,
    unreadCount: 1,
  });

  render(
    <DailyReviewPage
      snapshot={sampleSnapshot}
      onAsk={onAsk}
      onOpenSettings={vi.fn()}
      flash={flash}
    />,
  );

  expect(
    await screen.findByText("贵州茅台：关于2026年中期利润分配方案的公告"),
  ).toBeTruthy();
  expect(screen.getByText("每日 07:30 自动复盘前一日")).toBeTruthy();
  const link = screen.getByRole("link", {
    name: /巨潮资讯网.*关于2026年中期利润分配方案的公告/,
  }) as HTMLAnchorElement;
  expect(link.href).toBe("https://static.cninfo.com.cn/finalpage/1.PDF");

  // Filter to official announcements only
  fireEvent.click(screen.getByRole("button", { name: "官方公告" }));
  expect(screen.queryByText("昨日组合复盘：白酒仓位保持稳健")).toBeNull();
  expect(
    screen.getByText("贵州茅台：关于2026年中期利润分配方案的公告"),
  ).toBeTruthy();

  // Mark item read and ask AI
  fireEvent.click(screen.getByRole("button", { name: "已读" }));
  await waitFor(() =>
    expect(dailyReviewApi.markDailyReviewRead).toHaveBeenCalledWith({
      id: "filing:2026-11-20:cninfo:1",
    }),
  );

  fireEvent.click(screen.getByRole("button", { name: "问 AI 深聊" }));
  expect(onAsk).toHaveBeenCalledWith("请解读贵州茅台最新中期分红公告。");
});

it("saves schedule settings", async () => {
  const flash = vi.fn();
  vi.mocked(dailyReviewApi.saveDailyReviewSettings).mockResolvedValue({
    enabled: true,
    scheduleTime: "08:00",
    scope: "holdingsOnly",
    webSearch: true,
  });

  render(
    <DailyReviewPage
      snapshot={sampleSnapshot}
      onAsk={vi.fn()}
      onOpenSettings={vi.fn()}
      flash={flash}
    />,
  );

  await screen.findByText("每日 07:30 自动复盘前一日");
  fireEvent.click(screen.getByRole("button", { name: "复盘设置" }));
  fireEvent.change(screen.getByDisplayValue("07:30"), {
    target: { value: "08:00" },
  });
  fireEvent.change(screen.getByDisplayValue("当前持仓 + 个人自选"), {
    target: { value: "holdingsOnly" },
  });
  fireEvent.click(screen.getByRole("button", { name: "保存设置" }));
  await waitFor(() =>
    expect(dailyReviewApi.saveDailyReviewSettings).toHaveBeenCalledWith({
      enabled: true,
      scheduleTime: "08:00",
      scope: "holdingsOnly",
      webSearch: true,
    }),
  );
});

<<<<<<< HEAD
it("paginates initial feed cards to 20 and serves cached feed across remounts until invalidated", async () => {
  const manyItems = Array.from({ length: 25 }, (_, idx) => ({
    ...sampleFeed.items[0],
    id: `item-${idx}`,
    title: `复盘动态 ${idx + 1}`,
    createdAt: `2026-11-20T${String(23 - Math.floor(idx / 2)).padStart(2, "0")}:${idx % 2 === 0 ? "30" : "00"}:00Z`,
  }));
  vi.mocked(dailyReviewApi.getDailyReviewFeed).mockResolvedValue({
    ...sampleFeed,
    items: manyItems,
  });
  setWebToken("daily-review-cache-token");
  try {
    const first = render(
      <DailyReviewPage
        snapshot={sampleSnapshot}
        onAsk={vi.fn()}
        onOpenSettings={vi.fn()}
        flash={vi.fn()}
      />,
    );
    expect(await screen.findByText("复盘动态 1")).toBeTruthy();
    expect(screen.queryByText("复盘动态 25")).toBeNull();
    fireEvent.click(
      screen.getByRole("button", { name: "加载更多（剩余 5 条）" }),
    );
    expect(screen.getByText("复盘动态 25")).toBeTruthy();
    expect(dailyReviewApi.getDailyReviewFeed).toHaveBeenCalledTimes(1);

    // Remounting while cache is fresh renders immediately without loading state or extra fetch.
    first.unmount();
    render(
      <DailyReviewPage
        snapshot={sampleSnapshot}
        onAsk={vi.fn()}
        onOpenSettings={vi.fn()}
        flash={vi.fn()}
      />,
    );
    expect(screen.getByText("复盘动态 1")).toBeTruthy();
    expect(dailyReviewApi.getDailyReviewFeed).toHaveBeenCalledTimes(1);

    // SERVER_DATA_UPDATED triggers background revalidation without clearing the rendered feed.
    window.dispatchEvent(new Event(SERVER_DATA_UPDATED));
    await waitFor(() =>
      expect(dailyReviewApi.getDailyReviewFeed).toHaveBeenCalledTimes(2),
    );
  } finally {
    cleanup();
    setWebToken();
    localStorage.clear();
    sessionStorage.clear();
  }
=======
it("uses compact selects for symbols and multi-day filters, hides redundant controls, and resets filtered empty state", async () => {
  render(
    <DailyReviewPage
      snapshot={sampleSnapshot}
      onAsk={vi.fn()}
      onOpenSettings={vi.fn()}
      flash={vi.fn()}
    />,
  );

  await screen.findByText("贵州茅台：关于2026年中期利润分配方案的公告");
  // Single-day feed omits the redundant date select, and symbol filter uses a compact select instead of chip rows.
  expect(screen.queryByRole("combobox", { name: "按复盘日期筛选" })).toBeNull();
  expect(screen.queryByRole("button", { name: "全部标的" })).toBeNull();
  const symbolSelect = screen.getByRole("combobox", {
    name: "按标的筛选",
  }) as HTMLSelectElement;
  expect(symbolSelect.value).toBe("");

  // Switching to a category with zero items offers one-click reset.
  fireEvent.click(screen.getByRole("button", { name: "持仓变动" }));
  expect(screen.getByText("当前筛选条件下没有动态")).toBeTruthy();
  fireEvent.click(screen.getAllByRole("button", { name: "重置筛选" })[0]);
  expect(
    screen.getByText("贵州茅台：关于2026年中期利润分配方案的公告"),
  ).toBeTruthy();

  cleanup();
  vi.mocked(dailyReviewApi.getDailyReviewFeed).mockResolvedValueOnce({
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
  render(
    <DailyReviewPage
      snapshot={sampleSnapshot}
      onAsk={vi.fn()}
      onOpenSettings={vi.fn()}
      flash={vi.fn()}
    />,
  );
  await screen.findByText("贵州茅台：关于2026年中期利润分配方案的公告");
  fireEvent.change(screen.getByRole("combobox", { name: "按复盘日期筛选" }), {
    target: { value: "2026-11-19" },
  });
  expect(
    screen.queryByText("贵州茅台：关于2026年中期利润分配方案的公告"),
  ).toBeNull();
  expect(screen.getByText("昨日组合复盘：白酒仓位保持稳健")).toBeTruthy();

  fireEvent.change(screen.getByRole("combobox", { name: "按标的筛选" }), {
    target: { value: "600519.SS" },
  });
  expect(screen.getByText("当前筛选条件下没有动态")).toBeTruthy();
});

it("hides the filter toolbar when there are no feed items yet", async () => {
  vi.mocked(dailyReviewApi.getDailyReviewFeed).mockResolvedValueOnce({
    ...sampleFeed,
    unreadCount: 0,
    runs: [],
    items: [],
  });

  render(
    <DailyReviewPage
      snapshot={sampleSnapshot}
      onAsk={vi.fn()}
      onOpenSettings={vi.fn()}
      flash={vi.fn()}
    />,
  );

  await screen.findByText("还没有每日复盘动态");
  expect(screen.queryByRole("group", { name: "动态类型筛选" })).toBeNull();
  expect(screen.queryByRole("combobox", { name: "按标的筛选" })).toBeNull();
>>>>>>> main
});
