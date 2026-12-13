// @vitest-environment jsdom
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { prepareDataReplacement } from "./api/account";
import { deleteHolding, saveHoldingTrade, saveProfile } from "./api/portfolio";
import { httpRequest } from "./lib/httpClient";
import { setWebToken } from "./lib/webSession";
import type { FinancialProfile } from "./types/user";
const res = (body: unknown, rev = "10", status = 200) =>
  new Response(JSON.stringify(body), {
    status,
    headers: {
      "content-type": "application/json",
      ...(rev ? { "x-data-revision": rev } : {}),
    },
  });
const login = (tok: string, id: string) =>
  setWebToken(tok, Math.floor(Date.now() / 1000) + 3600, {
    email: `${id}@test`,
    userId: `u-${id}`,
  });
beforeEach(() => (localStorage.clear(), login("tok-a", "a")));
afterEach(() => (vi.unstubAllGlobals(), localStorage.clear()));
it("resolves lost financial writes without duplicating mutations and enforces revision pinning", async () => {
  const current = { holdings: [], cashBalances: [{ amount: "900.01" }] };
  const fetcher = vi
    .fn()
    .mockRejectedValueOnce(new TypeError("reset"))
    .mockResolvedValueOnce(res({ committed: true, snapshot: current }, "91"));
  vi.stubGlobal("fetch", fetcher);
  expect(
    await saveHoldingTrade({
      requestId: "r1",
      kind: "buy",
      holdingId: "h1",
      expectedRevision: "1",
      newHolding: null,
      occurredOn: "2026-01-01",
      sequence: 1,
      quantity: "1",
      price: "100",
      grossAmount: "100",
      fees: "0",
      taxes: "0",
      account: "broker",
      externalId: "",
      note: "",
    }),
  ).toEqual(current);
  expect(String(fetcher.mock.calls[1][0])).toContain(
    "/financial-operations/resolve",
  );
  const delFetch = vi.fn().mockResolvedValueOnce(res(current, "92"));
  vi.stubGlobal("fetch", delFetch);
  await deleteHolding("h1", "91");
  expect(delFetch).toHaveBeenCalledOnce();
});
it("expires session on 401, ignores late old-account responses, and pins backup revision for replacement", async () => {
  const expired = vi.fn();
  window.addEventListener("mario:session-expired", expired);
  vi.stubGlobal(
    "fetch",
    vi.fn().mockResolvedValueOnce(res({ error: "请登录" }, "", 401)),
  );
  await expect(httpRequest("/snapshot")).rejects.toThrow();
  expect(expired).toHaveBeenCalledOnce();
  window.removeEventListener("mario:session-expired", expired);
  login("tok-b", "b");
  const f = vi
    .fn()
    .mockResolvedValueOnce(res({ schemaVersion: 35, tables: [] }, "55"))
    .mockResolvedValueOnce(res({ ok: true }, "56"));
  vi.stubGlobal("fetch", f);
  await (
    await prepareDataReplacement()
  ).replace({ schemaVersion: 35, tables: [] });
  expect(new Headers(f.mock.calls[1][1].headers).get("If-Match")).toBe("55");
  vi.stubGlobal(
    "fetch",
    vi.fn().mockResolvedValueOnce(res({ error: "冲突" }, "57", 409)),
  );
  await expect(
    saveProfile({ baseCurrency: "CNY" } as FinancialProfile),
  ).rejects.toThrow(/冲突/);
});
