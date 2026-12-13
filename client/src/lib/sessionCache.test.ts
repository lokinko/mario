// @vitest-environment jsdom
import { afterEach, expect, it, vi } from "vitest";
import { accountSession, resetAccountSession } from "./accountSession";
import * as SC from "./sessionCache";
afterEach(() => {
  sessionStorage.clear();
  resetAccountSession();
});
it("deduplicates and consumes prefetched promises within one account session", async () => {
  const session = accountSession("token-a", "/api");
  const loader = vi.fn().mockResolvedValue({ ok: true });
  const first = SC.prefetchForSession(session, "watch:board", loader);
  const second = SC.prefetchForSession(session, "watch:board", loader);
  expect(second).toBe(first);
  expect(loader).toHaveBeenCalledTimes(1);
  const consumed = await SC.consumePrefetch(session, "watch:board", loader);
  expect(consumed).toEqual({ ok: true });
  expect(loader).toHaveBeenCalledTimes(1);
  await SC.consumePrefetch(session, "watch:board", loader);
  expect(loader).toHaveBeenCalledTimes(2);
});
it("isolates sessionStorage snapshots per token and clears them on sign-out", () => {
  const alice = accountSession("token-alice", "/api");
  SC.writeSessionCache(alice, "snapshot", { user: "alice" });
  expect(SC.readSessionCache(alice, "snapshot")).toEqual({ user: "alice" });
  resetAccountSession();
  const bob = accountSession("token-bob", "/api");
  expect(SC.readSessionCache(bob, "snapshot")).toBeNull();
  SC.writeSessionCache(bob, "snapshot", { user: "bob" });
  SC.clearSessionCacheForToken("/api", "token-alice");
  resetAccountSession();
  expect(
    SC.readSessionCache(accountSession("token-alice", "/api"), "snapshot"),
  ).toBeNull();
  resetAccountSession();
  expect(
    SC.readSessionCache(accountSession("token-bob", "/api"), "snapshot"),
  ).toEqual({ user: "bob" });
});
it("never persists cache entries when signed out", () => {
  const signedOut = accountSession(undefined, "/api");
  SC.writeSessionCache(signedOut, "snapshot", { leaked: true });
  expect(sessionStorage.length).toBe(0);
  expect(SC.readSessionCache(signedOut, "snapshot")).toBeNull();
});
