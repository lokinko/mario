// @vitest-environment jsdom
import { act, cleanup, renderHook } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { recordActivity } from "../api/activity";
import { useActivityTracking } from "./useActivityTracking";

vi.mock("../api/activity", () => ({
  recordActivity: vi.fn().mockResolvedValue({ ok: true }),
}));
afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.restoreAllMocks();
  vi.clearAllMocks();
});
const tick = async (ms: number) => {
  await act(async () => {
    await vi.advanceTimersByTimeAsync(ms);
  });
};

it("samples visible foreground use, pauses after idle and resumes on interaction", async () => {
  vi.useFakeTimers();
  vi.setSystemTime(new Date("2026-11-13T04:00:00Z"));
  vi.spyOn(document, "visibilityState", "get").mockReturnValue("visible");
  const { unmount } = renderHook(() => useActivityTracking("watch"));
  await tick(0);
  expect(recordActivity).toHaveBeenCalledTimes(1);
  await tick(30000);
  expect(recordActivity).toHaveBeenCalledTimes(1);
  await tick(270000);
  expect(recordActivity).toHaveBeenCalledTimes(5);
  await tick(300000);
  expect(recordActivity).toHaveBeenCalledTimes(5);
  await act(async () => {
    // Scroll events from nested panels do not bubble to the window.
    document.body.dispatchEvent(new Event("scroll", { bubbles: false }));
  });
  expect(recordActivity).toHaveBeenCalledTimes(6);
  const signal = vi.mocked(recordActivity).mock.calls.at(-1)![1];
  unmount();
  expect(signal.aborted).toBe(true);
  await tick(60000);
  expect(recordActivity).toHaveBeenCalledTimes(6);
});

it("does not sample hidden tabs, records page changes and tolerates failures", async () => {
  vi.useFakeTimers();
  vi.setSystemTime(new Date("2026-11-13T04:00:00Z"));
  const visibility = vi
    .spyOn(document, "visibilityState", "get")
    .mockReturnValue("hidden");
  const { rerender } = renderHook(
    ({ page }: { page: "watch" | "facts" }) => useActivityTracking(page),
    { initialProps: { page: "watch" } },
  );
  await tick(60000);
  expect(recordActivity).not.toHaveBeenCalled();
  visibility.mockReturnValue("visible");
  vi.mocked(recordActivity).mockRejectedValueOnce(new Error("offline"));
  await act(async () => {
    document.dispatchEvent(new Event("visibilitychange"));
  });
  await tick(30000);
  expect(recordActivity).toHaveBeenCalledTimes(2);
  rerender({ page: "facts" });
  await tick(0);
  expect(recordActivity).toHaveBeenCalledTimes(2);
  await tick(300);
  expect(recordActivity).toHaveBeenCalledTimes(3);
  expect(recordActivity).toHaveBeenLastCalledWith(
    "facts",
    expect.any(AbortSignal),
  );
});

it("debounces rapid page switches and suppresses duplicate reports within the same minute", async () => {
  vi.useFakeTimers();
  vi.setSystemTime(new Date("2026-11-13T04:00:00Z"));
  vi.spyOn(document, "visibilityState", "get").mockReturnValue("visible");
  const { rerender } = renderHook(
    ({ page }: { page: "watch" | "facts" | "review" | "settings" }) =>
      useActivityTracking(page),
    { initialProps: { page: "watch" } },
  );
  await tick(0);
  expect(recordActivity).toHaveBeenCalledTimes(1);
  expect(recordActivity).toHaveBeenLastCalledWith(
    "watch",
    expect.any(AbortSignal),
  );

  // Rapidly flipping through tabs should coalesce into a single report for the settled page.
  rerender({ page: "facts" });
  await tick(100);
  rerender({ page: "review" });
  await tick(100);
  rerender({ page: "settings" });
  await tick(100);
  expect(recordActivity).toHaveBeenCalledTimes(1);

  await tick(200);
  expect(recordActivity).toHaveBeenCalledTimes(2);
  expect(recordActivity).toHaveBeenLastCalledWith(
    "settings",
    expect.any(AbortSignal),
  );

  // Switching briefly away and back to the already-reported page within the same minute sends nothing.
  rerender({ page: "watch" });
  await tick(100);
  rerender({ page: "settings" });
  await tick(500);
  expect(recordActivity).toHaveBeenCalledTimes(2);
});
