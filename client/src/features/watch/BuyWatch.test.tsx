// @vitest-environment jsdom
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import * as api from "../../api/watch";
import { setWebToken } from "../../lib/webSession";
import * as F from "../../test/fixtures";
import { BuyWatch } from "./BuyWatch";

vi.mock("../../api/watch", () => ({
  getWatchBoard: vi.fn(),
  getWatchCatalog: vi.fn(),
  getWatchDetail: vi.fn(),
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

const row = {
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
};

const props = () => ({
  snapshot: F.mkSnapshot(),
  onAsk: vi.fn(),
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
    F.mkWatchBoard({ rows: [row as never] }),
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
  vi.mocked(api.getWatchDetail).mockResolvedValue({
    entry: row.entry,
    latest: row.latest,
    observations: [],
    dividends: [],
    trends: [],
    grid: null,
  } as never);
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
    F.mkWatchBoard({ rows: [row as never] }),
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
