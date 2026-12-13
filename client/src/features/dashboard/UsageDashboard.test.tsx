// @vitest-environment jsdom
import { afterEach, expect, it, vi } from "vitest";
import * as ActivityApi from "../../api/activity";
import { HttpError } from "../../lib/transport";
import { setWebToken } from "../../lib/webSession";
import * as F from "../../test/fixtures";
import { UsageDashboard } from "./UsageDashboard";
vi.mock("../../api/activity", () => ({ getUsageDashboard: vi.fn() }));
afterEach(() => {
  setWebToken();
  window.history.replaceState(null, "", "/");
  vi.resetAllMocks();
});
const fixture: ActivityApi.UsageDashboard = {
  marketPrices: {
    generatedAt: 1794528000,
    years: 10,
    targetThrough: "2026-11-13",
    universe: null,
    universeAttemptedAt: null,
    universeError: "",
    summary: {
      date: "2026-11-13",
      expected: 0,
      successful: 0,
      failed: 0,
      pending: 0,
      lagging: 0,
      updatedAt: 1794528000,
    },
    rows: [],
    daily: [],
  },
  generatedAt: 1794528000,
  days: 30,
  totalUsers: 2,
  dailyActive: 1,
  weeklyActive: 1,
  monthlyActive: 1,
  daily: [{ date: "2026-11-13", activeUsers: 1, activeMinutes: 3 }],
  registrations: [
    { date: "2026-11-13", newUsers: 1, totalUsers: 2 },
    { date: "2026-11-12", newUsers: 0, totalUsers: 1 },
  ],
  registeredBeforeTracking: 1,
  users: [
    {
      userId: "1",
      email: "one@example.test",
      lastSeen: 1794528000,
      activeDays: 1,
      activeMinutes: 3,
    },
    {
      userId: "2",
      email: "two@example.test",
      lastSeen: null,
      activeDays: 0,
      activeMinutes: 0,
    },
  ],
  pages: [{ page: "watch", activeUsers: 1, activeMinutes: 3 }],
};
it("navigates overview/users/prices, filters users, switches range, and clears on session expiry or 403", async () => {
  vi.mocked(ActivityApi.getUsageDashboard).mockImplementation(async (days) => ({
    ...fixture,
    days,
  }));
  const { unmount } = F.render(<UsageDashboard />);
  expect(await F.screen.findByText("买点观察")).toBeTruthy();
  expect(F.screen.queryByText("one@example.test")).toBeNull();
  F.click(/查看明细/);
  expect(window.location.hash).toBe("#prices");
  F.click(/返回总览/);
  F.click(/用户活跃明细/);
  expect(F.screen.getByText("one@example.test")).toBeTruthy();
  F.fill("搜索用户邮箱", "two@");
  expect(F.screen.queryByText("one@example.test")).toBeNull();
  F.fireEvent.click(F.screen.getByText("近 7 天"));
  await F.waitFor(() =>
    expect(ActivityApi.getUsageDashboard).toHaveBeenLastCalledWith(7),
  );
  F.fireEvent(window, new Event("mario:session-expired"));
  expect(F.screen.queryByText("two@example.test")).toBeNull();
  unmount();
  window.history.replaceState(null, "", "/#users");
  vi.mocked(ActivityApi.getUsageDashboard)
    .mockResolvedValueOnce(fixture)
    .mockRejectedValueOnce(new Error("网络错误"))
    .mockRejectedValueOnce(new HttpError("无权限", 403));
  F.render(<UsageDashboard />);
  expect(await F.screen.findByText("one@example.test")).toBeTruthy();
  const waitIdle = () =>
    F.waitFor(() =>
      expect(F.btn(/刷新数据/).classList.contains("ant-btn-loading")).toBe(
        false,
      ),
    );
  await waitIdle();
  F.click(/刷新数据/);
  expect(await F.screen.findByText("看板刷新失败")).toBeTruthy();
  await waitIdle();
  F.click(/刷新数据/);
  expect(await F.screen.findByText("无权查看全站统计")).toBeTruthy();
});
