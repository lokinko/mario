import { currentSession } from "../lib/webSession";
// @vitest-environment jsdom
import { act, cleanup, renderHook, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { getSnapshot } from "../api/portfolio";
import { getModelConfig } from "../api/settings";
import { SERVER_DATA_UPDATED } from "../lib/syncEvents";
import { accountSession, resetAccountSession } from "../lib/accountSession";
import {
  clearSessionCacheForToken,
  fetchSessionCache,
  invalidateSessionCache,
  readSessionCache,
  readSessionCacheEntry,
  writeSessionCache,
} from "../lib/sessionCache";
import type { ModelConfig } from "../types/ai";
import type { Snapshot } from "../types/user";
import fixture from "../test/emptySnapshot.json";
import { useApplicationData } from "./useApplicationData";

vi.mock("../api/portfolio", () => ({ getSnapshot: vi.fn() }));
vi.mock("../api/settings", () => ({ getModelConfig: vi.fn() }));
vi.mock("../lib/autoSync", () => ({
  startAutoSync: () => ({
    changed: vi.fn(),
    retry: vi.fn(),
    wake: vi.fn(),
    dispose: vi.fn(),
  }),
}));
const original = fixture as Snapshot;
const configured: ModelConfig = {
  provider: "openai-chat",
  baseUrl: "https://model.example.test/v1",
  model: "test",
  hasApiKey: true,
};
function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => {
    resolve = done;
  });
  return { promise, resolve };
}
beforeEach(() => {
  vi.resetAllMocks();
  currentSession().blockStaleWrites(false);
  vi.mocked(getSnapshot).mockResolvedValue(original);
  vi.mocked(getModelConfig).mockResolvedValue(configured);
});
afterEach(() => {
  cleanup();
  currentSession().blockStaleWrites(false);
});
async function start() {
  const hook = renderHook(() => useApplicationData("facts"));
  await waitFor(() => expect(hook.result.current.loading).toBe(false));
  return hook;
}

it("protects an open drawer draft from remote updates and accepts them after discard", async () => {
  const { result } = await start();
  act(() => result.current.markEdited("trade-drawer"));
  await act(async () => {
    expect(await result.current.loadRemoteData(true)).toBe(false);
  });
  expect(result.current.remotePending).toBe(true);
  expect(result.current.snapshot).toBe(original);
  await expect(currentSession().beforeDataWrite()).rejects.toThrow("其他设备");

  act(() => result.current.clearDraft("trade-drawer"));
  const newer = { ...original, updatedAt: "after-discard" };
  vi.mocked(getSnapshot).mockResolvedValueOnce(newer);
  await act(async () => {
    expect(await result.current.loadRemoteData(true)).toBe(true);
  });
  expect(result.current.snapshot).toBe(newer);
  expect(result.current.remotePending).toBe(false);
  expect(result.current.hasDraft()).toBe(false);
  await expect(currentSession().beforeDataWrite()).resolves.toBeUndefined();
});

it("keeps a draft started while the remote snapshot is loading and blocks stale writes", async () => {
  const { result } = await start();
  const pending = deferred<Snapshot>();
  vi.mocked(getSnapshot).mockReturnValueOnce(pending.promise);
  let refresh!: Promise<boolean>;
  act(() => {
    refresh = result.current.loadRemoteData(true);
    result.current.markEdited();
  });
  await act(async () => {
    pending.resolve({ ...original, updatedAt: "remote" });
    await refresh;
  });
  expect(result.current.snapshot).toBe(original);
  expect(result.current.remotePending).toBe(true);
  expect(result.current.remoteViewRevision).toBe(0);
  await expect(currentSession().beforeDataWrite()).rejects.toThrow("其他设备");
});
it("ignores an older refresh even if it completes after the latest refresh", async () => {
  const { result } = await start();
  const older = deferred<Snapshot>(),
    newer = { ...original, updatedAt: "newer" };
  vi.mocked(getSnapshot)
    .mockReturnValueOnce(older.promise)
    .mockResolvedValueOnce(newer);
  let first!: Promise<boolean>;
  act(() => {
    first = result.current.loadRemoteData();
  });
  await act(async () => {
    await result.current.loadRemoteData();
  });
  await act(async () => {
    older.resolve({ ...original, updatedAt: "older" });
    await first;
  });
  expect(result.current.snapshot).toBe(newer);
  expect(result.current.remoteViewRevision).toBe(1);
});
it.each(["snapshot", "model"] as const)(
  "keeps a saved first trade when an older refresh is waiting for %s",
  async (stage) => {
    const { result } = await start();
    const pendingSnapshot = deferred<Snapshot>();
    const pendingModel = deferred<ModelConfig>();
    if (stage === "snapshot")
      vi.mocked(getSnapshot).mockReturnValueOnce(pendingSnapshot.promise);
    else vi.mocked(getModelConfig).mockReturnValueOnce(pendingModel.promise);
    const saved = {
      ...original,
      updatedAt: "saved-first-trade",
      holdings: [{ id: "first-holding", quantity: 10 }],
      holdingTrades: [{ id: "first-trade", holdingId: "first-holding" }],
    } as Snapshot;
    const updated = vi.fn();
    window.addEventListener(SERVER_DATA_UPDATED, updated);
    try {
      let refresh!: Promise<boolean>;
      await act(async () => {
        refresh = result.current.loadRemoteData();
      });
      act(() => result.current.setSnapshot(saved));
      await act(async () => {
        pendingSnapshot.resolve(original);
        pendingModel.resolve(configured);
        expect(await refresh).toBe(false);
      });
      expect(result.current.snapshot).toBe(saved);
      expect(result.current.snapshot?.holdingTrades).toHaveLength(1);
      expect(result.current.snapshot?.holdings).toHaveLength(1);
      expect(result.current.remoteViewRevision).toBe(0);
      expect(updated).not.toHaveBeenCalled();
      await act(async () => {
        vi.mocked(getSnapshot).mockResolvedValueOnce(saved);
        expect(await result.current.loadRemoteData()).toBe(true);
      });
      expect(result.current.snapshot).toBe(saved);
      expect(result.current.remoteViewRevision).toBe(1);
    } finally {
      window.removeEventListener(SERVER_DATA_UPDATED, updated);
    }
  },
);
it("preserves usable model configuration and reports its independent refresh failure", async () => {
  const { result } = await start();
  const newer = { ...original, updatedAt: "newer" };
  vi.mocked(getSnapshot).mockResolvedValueOnce(newer);
  vi.mocked(getModelConfig).mockRejectedValueOnce(
    new Error("model unavailable"),
  );
  await act(async () => {
    await result.current.loadRemoteData();
  });
  expect(result.current.snapshot).toBe(newer);
  expect(result.current.model).toBe(configured);
  expect(result.current.modelError).toContain("model unavailable");
});
it("failed restore retains drafts and does not remove the stale-write guard", async () => {
  const { result } = await start();
  act(() => {
    result.current.markEdited();
  });
  await act(async () => {
    await result.current.loadRemoteData(true);
  });
  vi.mocked(getSnapshot).mockRejectedValueOnce(new Error("offline"));
  await act(async () => {
    await expect(result.current.refreshInvestmentData()).rejects.toThrow(
      "offline",
    );
  });
  expect(result.current.hasDraft()).toBe(true);
  expect(result.current.remotePending).toBe(true);
  expect(result.current.dataRevision).toBe(0);
  await expect(currentSession().beforeDataWrite()).rejects.toThrow("其他设备");
});
it("explicit refresh accepts data before clearing the draft and permits writes again", async () => {
  const { result } = await start();
  act(() => {
    result.current.markEdited();
  });
  await act(async () => {
    await result.current.loadRemoteData(true);
  });
  const newer = { ...original, updatedAt: "confirmed" };
  vi.mocked(getSnapshot).mockResolvedValueOnce(newer);
  await act(async () => {
    await result.current.acceptRemoteData();
  });
  expect(result.current.snapshot).toBe(newer);
  expect(result.current.hasDraft()).toBe(false);
  expect(result.current.remotePending).toBe(false);
  await expect(currentSession().beforeDataWrite()).resolves.toBeUndefined();
});
it("unmounted requests cannot publish a data-updated event", async () => {
  const { result, unmount } = await start();
  const pending = deferred<Snapshot>(),
    updated = vi.fn();
  window.addEventListener(SERVER_DATA_UPDATED, updated);
  try {
    vi.mocked(getSnapshot).mockReturnValueOnce(pending.promise);
    const refresh = result.current.loadRemoteData();
    unmount();
    pending.resolve(original);
    await expect(refresh).resolves.toBe(false);
    expect(updated).not.toHaveBeenCalled();
  } finally {
    window.removeEventListener(SERVER_DATA_UPDATED, updated);
  }
});

it("dispatches snapshot and model config refreshes concurrently in loadRemoteData", async () => {
  const { result } = await start();
  const pendingSnapshot = deferred<Snapshot>();
  const pendingModel = deferred<ModelConfig>();
  vi.mocked(getSnapshot).mockReturnValueOnce(pendingSnapshot.promise);
  vi.mocked(getModelConfig).mockReturnValueOnce(pendingModel.promise);

  let refresh!: Promise<boolean>;
  act(() => {
    refresh = result.current.loadRemoteData();
  });
  // Model config must already be requested before snapshot resolves (no serial waterfall).
  expect(getSnapshot).toHaveBeenCalledTimes(2);
  expect(getModelConfig).toHaveBeenCalledTimes(2);

  const newer = { ...original, updatedAt: "parallel-ok" };
  await act(async () => {
    pendingModel.resolve({ ...configured, model: "parallel-model" });
    pendingSnapshot.resolve(newer);
    expect(await refresh).toBe(true);
  });
  expect(result.current.snapshot).toBe(newer);
  expect(result.current.model?.model).toBe("parallel-model");
  expect(result.current.modelError).toBe("");
});

it("serves memory-first SWR cache entries, deduplicates in-flight reads, and cancels idle storage writes on sign-out", async () => {
  vi.useFakeTimers();
  const getItem = vi.spyOn(Storage.prototype, "getItem");
  const setItem = vi.spyOn(Storage.prototype, "setItem");
  const session = accountSession("mem-token", "/api");
  try {
    const payload = { companies: 263 };
    writeSessionCache(session, "watch:catalog", payload, { persist: "idle" });
    // Idle persistence must not synchronously block the main thread.
    expect(setItem).not.toHaveBeenCalled();
    // Subsequent reads return the exact in-memory object without hitting sessionStorage.
    expect(readSessionCache(session, "watch:catalog")).toBe(payload);
    expect(getItem).not.toHaveBeenCalled();

    // Invalidating marks entry stale while preserving the value for SWR paint.
    invalidateSessionCache(session, "watch:catalog");
    const stale = readSessionCacheEntry(session, "watch:catalog");
    expect(stale?.value).toBe(payload);
    expect(stale?.stale).toBe(true);

    // Concurrent fetches for the same key deduplicate to one loader invocation.
    const pending = deferred<{ ok: number }>();
    const loader = vi.fn().mockReturnValue(pending.promise);
    const p1 = fetchSessionCache(session, "dailyReview:feed", loader, {
      persist: "memory",
    });
    const p2 = fetchSessionCache(session, "dailyReview:feed", loader, {
      persist: "memory",
    });
    expect(loader).toHaveBeenCalledTimes(1);
    pending.resolve({ ok: 1 });
    expect(await Promise.all([p1, p2])).toEqual([{ ok: 1 }, { ok: 1 }]);
    expect(setItem).not.toHaveBeenCalled();

    // Clearing the token cancels pending idle writes and invalidates live memory cache.
    clearSessionCacheForToken("/api", "mem-token");
    await vi.runAllTimersAsync();
    expect(setItem).not.toHaveBeenCalled();
    expect(readSessionCache(session, "watch:catalog")).toBeNull();
  } finally {
    vi.useRealTimers();
    getItem.mockRestore();
    setItem.mockRestore();
    sessionStorage.clear();
    resetAccountSession();
  }
});
