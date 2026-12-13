// @vitest-environment jsdom
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import * as api from "../../api/watch";
import { SERVER_DATA_UPDATED } from "../../lib/syncEvents";
import { currentSession, setWebToken } from "../../lib/webSession";
import { readSessionCache } from "../../lib/sessionCache";
import * as F from "../../test/fixtures";
import * as Pres from "./presentation";
import { BuyWatch } from "./BuyWatch";

vi.mock("../../api/watch", () => ({
  getWatchBoard: vi.fn(),
  getWatchCatalog: vi.fn(),
  getWatchDetail: vi.fn(),
  getWatchCatalogDetail: vi.fn(),
  getDividendCalendar: vi.fn().mockResolvedValue({
    scope: "all",
    start: "2026-11-01",
    end: "2026-11-30",
    asOf: "2026-11-05",
    entries: [],
    coverage: [],
  }),
  saveWatch: vi.fn(),
  deleteWatch: vi.fn(),
  setWatchPinned: vi.fn(),
  readWatchAlerts: vi.fn(),
  saveWatchGrid: vi.fn(),
  refreshWatch: vi.fn(),
  saveWatchRules: vi.fn(),
}));

const screen: api.WatchScreen = {
  referenceDay: "2026-11-05",
  gap: null,
  continuousDividends: true,
  profitable: true,
  roePassed: null,
  averageRoe: null,
  lastReportYear: 2025,
  dividendAsOf: "2026-11-05",
  annualRefreshFailed: false,
};
const row = {
  screen,
  previousClose: { day: "2026-11-03", checks: [true, false, true] },
  entry: {
    symbol: "600900.SS",
    name: "长江电力",
    thesis: "稳定分红",
    createdAt: "2026-11-01",
    pinned: false,
  },
  latest: {
    rules: F.defaultRules,
    yieldMatchesRule: true,
    symbol: "600900.SS",
    observedOn: "2026-11-05",
    checkedAt: "2026-11-05T08:00:00Z",
    price: 28.5,
    dividendPerShare: "1.48",
    yieldPct: 5.2,
    daily: {
      lower: 27,
      middle: 29,
      upper: 31,
      distancePct: 1.5,
      reference: "lower",
      matchesRule: true,
    },
    weekly: {
      lower: 26,
      middle: 28.8,
      upper: 32,
      distancePct: -1,
      reference: "middle",
      matchesRule: true,
    },
    status: "attention",
    issues: [],
    sources: [],
    dividendEvents: [],
  },
  dividendPrices: [
    { yieldPct: 5, price: "29.60", reached: true, changePct: 3.8 },
  ],
  checkedAt: "2026-11-05T08:00:00Z",
  refreshFailed: false,
  alert: true,
} satisfies api.WatchRow;
function candidate(id: number, gap?: number): api.CatalogRow {
  const symbol = `6000${id.toString().padStart(2, "0")}.SS`;
  return {
    company: { symbol, name: "候选" + id, sources: [] },
    industryId: id % 2 ? "bank" : "energy",
    latest: {
      ...structuredClone(row.latest),
      symbol,
      status: gap === undefined ? "attention" : "waiting",
      daily: { ...row.latest.daily, matchesRule: gap === undefined },
    },
    screen: {
      ...screen,
      roePassed: true,
      gap:
        gap === undefined
          ? null
          : { condition: "daily", boundary: 29, changePct: gap },
    },
    checkedAt: row.checkedAt,
    checkedFor: screen.referenceDay,
    refreshFailed: false,
    dividendPrices: [],
  };
}
function withCandidates(rows: api.CatalogRow[]) {
  const industries = [
    { id: "bank", name: "银行" },
    { id: "energy", name: "能源" },
  ].map((i) => ({
    ...i,
    companies: rows.filter((r) => r.industryId === i.id).map((r) => r.company),
  }));
  vi.mocked(api.getWatchCatalog).mockResolvedValue({
    ...F.emptyCatalog(),
    catalog: { version: 8, verifiedOn: "2026-12-13", industries },
    rows,
  });
}

const props = () => ({
  snapshot: F.mkSnapshot(),
  flash: vi.fn(),
  onEdited: vi.fn(),
  onSaved: vi.fn(),
});

const mount = () => F.render(<BuyWatch {...props()} />);

beforeEach(() => {
  vi.clearAllMocks();
  sessionStorage.clear();
  localStorage.clear();
  setWebToken();
  vi.mocked(api.getWatchBoard).mockResolvedValue(
    F.mkWatchBoard({ rows: [row] }),
  );
  vi.mocked(api.getWatchCatalog).mockResolvedValue(
    F.emptyCatalog([
      {
        id: "water",
        name: "水电",
        companies: [
          {
            symbol: "600900.SS",
            name: "长江电力",
            industry: "水电",
            market: "cn",
          },
        ],
      },
    ]) as never,
  );
  vi.mocked(api.getWatchDetail).mockResolvedValue(row);
  vi.mocked(api.getDividendCalendar).mockResolvedValue({
    scope: "all",
    start: "2026-11-01",
    end: "2026-11-30",
    asOf: "2026-11-05",
    entries: [],
    coverage: [],
  });
});

afterEach(() => {
  F.cleanup();
  vi.restoreAllMocks();
});

it("loads watch board and catalog, filters by search, and switches to dividend calendar tab", async () => {
  mount();
  expect(await F.screen.findByText("长江电力")).toBeTruthy();
  F.click("分红日历", "radio");
  await F.waitFor(() => expect(api.getDividendCalendar).toHaveBeenCalled());
});

it("refreshes personal watchlist and handles catalog fallback on board failure", async () => {
  vi.mocked(api.refreshWatch).mockResolvedValue(
    F.mkWatchBoard({ rows: [row] }),
  );
  const { unmount } = mount();
  expect(await F.screen.findByText("长江电力")).toBeTruthy();
  const refresh = F.screen.queryByRole("button", { name: /检查最新收盘/ });
  if (refresh) {
    F.fireEvent.click(refresh);
    await F.waitFor(() => expect(api.refreshWatch).toHaveBeenCalled());
  }
  unmount();
  vi.mocked(api.getWatchBoard).mockRejectedValueOnce(new Error("board error"));
  mount();
  expect(await F.screen.findByText(/board error/)).toBeTruthy();
});

it("keeps watch and calendar subviews alive across mode switches and pauses polling when hidden", async () => {
  vi.useFakeTimers();
  vi.spyOn(document, "visibilityState", "get").mockReturnValue("visible");
  try {
    const view = F.render(<BuyWatch {...props()} active={true} />);
    await vi.waitFor(() => expect(api.getWatchBoard).toHaveBeenCalledTimes(1));
    await vi.waitFor(() =>
      expect(api.getWatchCatalog).toHaveBeenCalledTimes(1),
    );

    // Switch to calendar and back to watch: neither subview should refetch.
    F.fireEvent.click(F.screen.getByRole("radio", { name: "分红日历" }));
    await vi.waitFor(() =>
      expect(api.getDividendCalendar).toHaveBeenCalledTimes(1),
    );
    F.fireEvent.click(F.screen.getByRole("radio", { name: "买点观察" }));
    F.fireEvent.click(F.screen.getByRole("radio", { name: "分红日历" }));
    expect(api.getWatchBoard).toHaveBeenCalledTimes(1);
    expect(api.getWatchCatalog).toHaveBeenCalledTimes(1);
    expect(api.getDividendCalendar).toHaveBeenCalledTimes(1);

    // Switch back to watch and hide the entire page: 30s polling must stay paused.
    F.fireEvent.click(F.screen.getByRole("radio", { name: "买点观察" }));
    view.rerender(<BuyWatch {...props()} active={false} />);
    await vi.advanceTimersByTimeAsync(90_000);
    expect(api.getWatchBoard).toHaveBeenCalledTimes(1);
    expect(api.getWatchCatalog).toHaveBeenCalledTimes(1);
    expect(api.getDividendCalendar).toHaveBeenCalledTimes(1);
  } finally {
    vi.useRealTimers();
  }
});

it("keeps clear-filter inline inside the toolbar without an empty meta row and compacts row dates", async () => {
  const { container } = mount();
  const table = await F.screen.findByRole("table", { name: "观察公司对比" });
  expect(container.querySelector(".watch-result-meta")).toBeNull();
  expect(container.querySelector(".watch-row-date")).toBeNull();
  expect(
    F.within(table).getByRole("button", { name: /长江电力.*2026-11-05/ }),
  ).toBeTruthy();
  expect(F.screen.queryByRole("button", { name: "清除筛选" })).toBeNull();

  F.fireEvent.change(F.screen.getByRole("textbox", { name: "搜索观察公司" }), {
    target: { value: "长江" },
  });
  const toolbar = container.querySelector(".watch-toolbar") as HTMLElement;
  expect(
    F.within(toolbar).getByRole("button", { name: "清除筛选" }),
  ).toBeTruthy();
});

it("uses at most five current candidates across industries, orders full matches first and compares unrounded distances", async () => {
  const owned = { ...candidate(9), company: { ...row.entry, sources: [] } };
  const noMatch = candidate(8);
  noMatch.latest!.weekly!.matchesRule = false;
  noMatch.latest!.daily!.matchesRule = false;
  const higherYield = candidate(7);
  higherYield.latest!.yieldPct = 6;
  const stale = candidate(10);
  stale.latest!.observedOn = "2026-10-01";
  const incomplete = candidate(11);
  incomplete.latest!.issues = ["dividend_unavailable"];
  const failed = { ...candidate(12), refreshFailed: true };
  const pending = candidate(13);
  pending.screen!.referenceDay = null;
  const missing = candidate(14);
  missing.latest!.weekly = null;
  const rows = [
    owned,
    candidate(1, 0.1244),
    candidate(2, -0.1241),
    candidate(3),
    candidate(4, 0.12),
    candidate(5, 1),
    candidate(6, 9),
    higherYield,
    noMatch,
    stale,
    incomplete,
    failed,
    pending,
    missing,
  ];
  withCandidates(rows);
  mount();
  const table = await F.screen.findByRole("table", { name: "补充候选对比" });
  expect(
    F.within(table)
      .getAllByRole("button", { name: /^候选/ })
      .map((b) => b.querySelector("strong")?.textContent),
  ).toEqual(["候选7", "候选3", "候选4", "候选2", "候选1"]);
  expect(F.screen.getByText("新进入 · 日线达标")).toBeTruthy();
  expect(F.screen.getByText(/较 2026-11-03/)).toBeTruthy();
  expect(F.within(table).getByText(/还差日线 · 下跌/)).toBeTruthy();
  expect(F.screen.getAllByText("长江电力")).toHaveLength(1);
  F.click(/全部公司/, "tab");
  expect(F.screen.getByText("候选12")).toBeTruthy();
  expect(F.btn("已在自选长江电力").disabled).toBe(true);
  F.fill("达标项数", "unknown");
  expect(F.screen.queryByText("候选3")).toBeNull();
  expect(F.screen.getByText("候选12")).toBeTruthy();
  F.fill("行业筛选", "bank");
  expect(F.screen.queryByText("候选12")).toBeNull();
  F.click("清除筛选");
  F.fill("搜索观察公司", "600002.SH");
  await F.waitFor(() => expect(F.screen.queryByText("候选1")).toBeNull());
  expect(F.screen.getByText("候选2")).toBeTruthy();
});

it("keeps fundamental switches local, applies AND before the limit and counts unknown results", async () => {
  const rows = Array.from({ length: 7 }, (_, i) => candidate(i + 1));
  rows[0].screen!.profitable = false;
  rows[1].screen!.continuousDividends = false;
  rows[2].screen!.roePassed = null;
  withCandidates(rows);
  const options = props();
  F.render(<BuyWatch {...options} />);
  await F.screen.findByText("候选1");
  expect(
    F.screen
      .getAllByRole("checkbox")
      .every((b) => !(b as HTMLInputElement).checked),
  ).toBe(true);
  F.click("连续 5 年现金分红", "checkbox");
  expect(F.screen.queryByText("候选2")).toBeNull();
  expect(F.screen.getByText("候选6")).toBeTruthy();
  F.click("连续 3 年扣非盈利", "checkbox");
  expect(F.screen.queryByText("候选1")).toBeNull();
  expect(F.screen.getByText("候选7")).toBeTruthy();
  F.click("3 年平均 ROE ≥ 10%", "checkbox");
  expect(F.screen.queryByText("长江电力")).toBeNull();
  expect(F.screen.queryByText("候选3")).toBeNull();
  expect(F.screen.getByText(/基本面数据不足，已略过 2 家/)).toBeTruthy();
  F.click("3 年平均 ROE ≥ 10%", "checkbox");
  expect(F.screen.getByText("长江电力")).toBeTruthy();
  expect(api.saveWatchRules).not.toHaveBeenCalled();
  expect(api.readWatchAlerts).not.toHaveBeenCalled();
  expect(options.onEdited).not.toHaveBeenCalled();
});
it("shows changes only with two valid closes, and keeps the last known status when checks fail", () => {
  const today = {
    ...row,
    latest: {
      ...row.latest,
      daily: { ...row.latest.daily, matchesRule: false },
    },
  };
  expect(
    Pres.changeLabel({
      ...today,
      previousClose: { day: "2026-11-04", checks: [true, true, true] },
    }),
  ).toBe("已退出 · 日线不再达标");
  expect(
    Pres.changeLabel({
      ...today,
      previousClose: { day: "2026-11-04", checks: [false, true, true] },
    }),
  ).toBe("条件变化 · 股息率达标 · 日线不再达标");
  expect(Pres.changeLabel({ ...today, previousClose: null })).toBe(
    "首次有效观察",
  );
  expect(Pres.changeLabel({ ...row, refreshFailed: true })).toBe(
    "上次有效 2026-11-05 · 三项满足",
  );
  expect(
    Pres.changeLabel({
      ...row,
      latest: { ...row.latest, status: "incomplete" },
    }),
  ).toBe("上次有效 2026-11-03 · 2 / 3 达标");
  expect(
    Pres.changeLabel({
      ...row,
      screen: { ...screen, referenceDay: "2026-11-06" },
    }),
  ).not.toMatch(/新进入/);
  expect(Pres.changeLabel(today)).toBe("继续等待");
});

it("fetches evidence without a quote and keeps unknown years distinct from zeros", async () => {
  const summary = { ...row, latest: null, alert: false, previousClose: null };
  vi.mocked(api.getWatchBoard).mockResolvedValue(
    F.mkWatchBoard({ rows: [summary] }),
  );
  vi.mocked(api.getWatchDetail).mockResolvedValue({
    ...summary,
    screen: {
      ...screen,
      annualRefreshFailed: true,
      evidence: {
        dividends: [
          {
            year: 2025,
            paid: true,
            events: [
              {
                exDate: "2025-08-12",
                reportDate: "2024-12-31",
                cashPerTen: "3.25",
                bonusPerTen: "0",
                transferPerTen: "0",
              },
            ],
          },
          { year: 2024, paid: false, events: [] },
          { year: 2023, paid: null, events: [] },
        ],
        reports: [
          {
            period: "2025-12-31",
            disclosedOn: "2026-04-15",
            adjustedProfit: "123456789.12",
            weightedRoe: null,
          },
        ],
        annualSource: "https://example.test/report",
        fetchedAt: "2026-04-28T01:20:00Z",
        dividendSources: ["https://example.test/dividend"],
        dividendFetchedAt: "2026-11-05T08:30:00Z",
      },
    },
  });
  mount();
  await F.screen.findByText("长江电力");
  F.click(/长江电力.*尚无行情/);
  const table = await F.screen.findByRole("table", { name: "年度现金分红" });
  expect(F.within(table).getByText("2025-08-12 · 3.25")).toBeTruthy();
  expect(F.within(table).getByText("未知")).toBeTruthy();
  expect(F.within(table).getByText("无")).toBeTruthy();
  expect(F.screen.getByText("123,456,789.12")).toBeTruthy();
  expect(F.screen.getByText(/年报更新失败/)).toBeTruthy();
  expect(
    F.screen
      .getByRole("link", { name: "东方财富年报指标" })
      .getAttribute("href"),
  ).toBe("https://example.test/report");
});
it("loads a supplemental company from public details and adding it moves it to personal rows only", async () => {
  const c = candidate(1);
  withCandidates([c]);
  vi.mocked(api.getWatchCatalogDetail).mockResolvedValue(c);
  mount();
  await F.screen.findByText("候选1");
  F.click(/^候选1.*未持有/);
  expect(api.getWatchCatalogDetail).toHaveBeenCalledWith(
    c.company.symbol,
    expect.anything(),
  );
  expect(api.getWatchDetail).not.toHaveBeenCalled();
  const joined = {
    ...row,
    entry: { ...row.entry, ...c.company, thesis: "" },
    latest: null,
  };
  vi.mocked(api.saveWatch).mockResolvedValue(joined.entry);
  vi.mocked(api.getWatchBoard).mockResolvedValue(
    F.mkWatchBoard({ rows: [row, joined] }),
  );
  F.click("加入自选");
  await F.waitFor(() => expect(F.screen.queryByRole("dialog")).toBeNull());
  expect(api.saveWatch).toHaveBeenCalledWith(
    { symbol: c.company.symbol, name: c.company.name, thesis: "" },
    true,
  );
  expect(F.screen.getAllByText("候选1")).toHaveLength(1);
  expect(F.screen.queryByRole("table", { name: "补充候选对比" })).toBeNull();
});
it("never mixes catalog results with different rules or an unavailable personal board", async () => {
  withCandidates([candidate(1)]);
  vi.mocked(api.getWatchBoard).mockResolvedValue(
    F.mkWatchBoard({ rules: { ...F.defaultRules, minYieldBps: 600 } }),
  );
  const first = mount();
  await F.screen.findByText(/两个列表的规则尚未同步/);
  expect(F.screen.queryByText("候选1")).toBeNull();
  first.unmount();
  vi.mocked(api.getWatchBoard).mockRejectedValue(new Error("未能读取自选"));
  mount();
  await F.screen.findByText(/未能读取自选/);
  expect(F.screen.queryByText("候选1")).toBeNull();
  F.click(/全部公司/, "tab");
  expect(F.screen.getByText("候选1")).toBeTruthy();
  expect(F.btn("加入自选候选1").disabled).toBe(true);
});

it("ignores an older response in both the view and the session cache after reloading", async () => {
  setWebToken("private-screen-test");
  const session = currentSession();
  let resolve!: (v: api.WatchBoard) => void;
  vi.mocked(api.getWatchBoard).mockReturnValueOnce(
    new Promise((r) => {
      resolve = r;
    }),
  );
  mount();
  await F.waitFor(() => expect(api.getWatchBoard).toHaveBeenCalledTimes(1));
  F.act(() => {
    window.dispatchEvent(new Event(SERVER_DATA_UPDATED));
  });
  await F.screen.findByText("长江电力");
  await F.act(async () => {
    resolve(F.mkWatchBoard());
  });
  expect(F.screen.getByText("长江电力")).toBeTruthy();
  expect(
    readSessionCache<api.WatchBoard>(session, "watch:board")?.rows[0].entry
      .symbol,
  ).toBe(row.entry.symbol);
});
it("lets personal checks finish before a server update reloads both lists", async () => {
  let finish!: (v: api.WatchBoard) => void;
  vi.mocked(api.refreshWatch).mockReturnValueOnce(
    new Promise((r) => {
      finish = r;
    }),
  );
  mount();
  await F.screen.findByText("长江电力");
  F.click(/检查最新收盘/);
  F.act(() => {
    window.dispatchEvent(new Event(SERVER_DATA_UPDATED));
  });
  expect(api.getWatchBoard).toHaveBeenCalledTimes(1);
  expect(api.getWatchCatalog).toHaveBeenCalledTimes(1);
  await F.act(async () => {
    finish(F.mkWatchBoard({ rows: [row] }));
  });
  await F.waitFor(() => expect(api.getWatchCatalog).toHaveBeenCalledTimes(2));
  expect(api.getWatchBoard).toHaveBeenCalledTimes(2);
  expect(F.btn(/检查最新收盘/).disabled).toBe(false);
});
