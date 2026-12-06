import {
  getAllocation,
  getDividendIncome,
  type Allocation,
  type DividendIncome,
} from "../../api/portfolio";
import { DATA_SAVED, SERVER_DATA_UPDATED } from "../../lib/syncEvents";
import { currentSession } from "../../lib/webSession";
import type { Snapshot } from "../../types/user";

interface CacheEntry<T> {
  key: string;
  value?: T;
  promise?: Promise<T>;
}

let dividendBySession = new WeakMap<object, CacheEntry<DividendIncome>>();
let dividendBySnapshot = new WeakMap<Snapshot, CacheEntry<DividendIncome>>();
let allocationBySession = new WeakMap<object, CacheEntry<Allocation>>();
let allocationBySnapshot = new WeakMap<Snapshot, CacheEntry<Allocation>>();
let versionNonce = 0;

export function resetPortfolioMetricsCache() {
  versionNonce += 1;
  dividendBySession = new WeakMap();
  dividendBySnapshot = new WeakMap();
  allocationBySession = new WeakMap();
  allocationBySnapshot = new WeakMap();
}

if (typeof window !== "undefined") {
  window.addEventListener(DATA_SAVED, resetPortfolioMetricsCache);
  window.addEventListener(SERVER_DATA_UPDATED, resetPortfolioMetricsCache);
}

function snapshotMetricsKey(snapshot: Snapshot): string | null {
  if (!snapshot?.updatedAt) return null;
  const session = currentSession();
  const baseCurrency = snapshot.profile?.baseCurrency ?? "";
  const totalValue =
    snapshot.accounting?.totalValue ?? String(snapshot.totalValue ?? "");
  const holdingCount = Array.isArray(snapshot.holdings)
    ? snapshot.holdings.length
    : 0;
  const cashCount = Array.isArray(snapshot.cashBalances)
    ? snapshot.cashBalances.length
    : 0;
  const tradeCount = Array.isArray(snapshot.holdingTrades)
    ? snapshot.holdingTrades.length
    : 0;
  return [
    session.baseUrl,
    session.token ?? "",
    session.revision ?? "",
    versionNonce,
    snapshot.updatedAt,
    baseCurrency,
    totalValue,
    holdingCount,
    cashCount,
    tradeCount,
  ].join("\0");
}

function readCached<T>(
  snapshot: Snapshot,
  bySession: WeakMap<object, CacheEntry<T>>,
  bySnapshot: WeakMap<Snapshot, CacheEntry<T>>,
): T | null {
  const key = snapshotMetricsKey(snapshot);
  if (key !== null) {
    const entry = bySession.get(currentSession());
    if (entry && entry.key === key && entry.value !== undefined)
      return entry.value;
    return null;
  }
  const entry = bySnapshot.get(snapshot);
  return entry?.value !== undefined ? entry.value : null;
}

function loadCached<T>(
  snapshot: Snapshot,
  bySession: WeakMap<object, CacheEntry<T>>,
  bySnapshot: WeakMap<Snapshot, CacheEntry<T>>,
  fetcher: () => Promise<T>,
): Promise<T> {
  const key = snapshotMetricsKey(snapshot);
  if (key !== null) {
    const session = currentSession();
    const existing = bySession.get(session);
    if (existing && existing.key === key) {
      if (existing.value !== undefined) return Promise.resolve(existing.value);
      if (existing.promise) return existing.promise;
    }
    const entry: CacheEntry<T> = { key };
    const promise = fetcher()
      .then((value) => {
        entry.value = value;
        entry.promise = undefined;
        return value;
      })
      .catch((error) => {
        if (bySession.get(session) === entry) bySession.delete(session);
        throw error;
      });
    entry.promise = promise;
    bySession.set(session, entry);
    return promise;
  }

  const existing = bySnapshot.get(snapshot);
  if (existing) {
    if (existing.value !== undefined) return Promise.resolve(existing.value);
    if (existing.promise) return existing.promise;
  }
  const entry: CacheEntry<T> = { key: "" };
  const promise = fetcher()
    .then((value) => {
      entry.value = value;
      entry.promise = undefined;
      return value;
    })
    .catch((error) => {
      if (bySnapshot.get(snapshot) === entry) bySnapshot.delete(snapshot);
      throw error;
    });
  entry.promise = promise;
  bySnapshot.set(snapshot, entry);
  return promise;
}

export function readCachedDividendIncome(
  snapshot: Snapshot,
): DividendIncome | null {
  return readCached(snapshot, dividendBySession, dividendBySnapshot);
}

export function loadDividendIncome(
  snapshot: Snapshot,
): Promise<DividendIncome> {
  return loadCached(
    snapshot,
    dividendBySession,
    dividendBySnapshot,
    getDividendIncome,
  );
}

export function readCachedAllocation(snapshot: Snapshot): Allocation | null {
  return readCached(snapshot, allocationBySession, allocationBySnapshot);
}

export function loadAllocation(snapshot: Snapshot): Promise<Allocation> {
  return loadCached(
    snapshot,
    allocationBySession,
    allocationBySnapshot,
    getAllocation,
  );
}
