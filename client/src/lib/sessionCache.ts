import type { AccountSession } from "./accountSession";

export type CachePersistMode = "sync" | "idle" | "memory";

export interface SessionCacheEntry<T> {
  value: T;
  updatedAt: number;
  stale: boolean;
}

interface InternalEntry {
  value: unknown;
  updatedAt: number;
  seq: number;
  stale: boolean;
  version?: string;
}

const prefetchInflight = new WeakMap<
  AccountSession,
  Map<string, Promise<unknown>>
>();
const fetchInflight = new WeakMap<
  AccountSession,
  Map<string, Promise<unknown>>
>();
const memoryCache = new WeakMap<AccountSession, Map<string, InternalEntry>>();
const pendingStorageWrites = new Map<
  string,
  { prefix: string; cancel: () => void }
>();
const prefixClearedAt = new Map<string, number>();
let globalClearedAt = 0;
let clearSeq = 0;

const CACHE_PREFIX = "mario.cache:";

function fingerprint(value: string): string {
  // Fast non-cryptographic hash so raw bearer tokens never appear in storage keys.
  let h1 = 0x811c9dc5;
  let h2 = 0x9e3779b9;
  for (let i = 0; i < value.length; i += 1) {
    const ch = value.charCodeAt(i);
    h1 = Math.imul(h1 ^ ch, 0x01000193);
    h2 = Math.imul(h2 ^ ch, 0x85ebca6b);
  }
  return `${(h1 >>> 0).toString(36)}_${(h2 >>> 0).toString(36)}`;
}

function accountPrefix(baseUrl: string, token: string): string {
  return `${CACHE_PREFIX}${fingerprint(`${baseUrl}\0${token}`)}:`;
}

function sessionMemory(session: AccountSession): Map<string, InternalEntry> {
  let map = memoryCache.get(session);
  if (!map) {
    map = new Map();
    memoryCache.set(session, map);
  }
  return map;
}

function clearedThreshold(prefix: string): number {
  return Math.max(globalClearedAt, prefixClearedAt.get(prefix) ?? 0);
}

function cancelPendingWrite(fullKey: string): void {
  const pending = pendingStorageWrites.get(fullKey);
  if (!pending) return;
  pending.cancel();
  pendingStorageWrites.delete(fullKey);
}

function scheduleIdle(callback: () => void): () => void {
  const host = globalThis as typeof globalThis & {
    requestIdleCallback?: (
      fn: () => void,
      options?: { timeout: number },
    ) => number;
    cancelIdleCallback?: (id: number) => void;
  };
  if (typeof host.requestIdleCallback === "function") {
    const id = host.requestIdleCallback(callback, { timeout: 1000 });
    return () => host.cancelIdleCallback?.(id);
  }
  const id = setTimeout(callback, 0);
  return () => clearTimeout(id);
}

export function prefetchForSession<T>(
  session: AccountSession,
  key: string,
  loader: () => Promise<T>,
): Promise<T> {
  let map = prefetchInflight.get(session);
  if (!map) {
    map = new Map();
    prefetchInflight.set(session, map);
  }
  const existing = map.get(key) as Promise<T> | undefined;
  if (existing) return existing;
  const promise = loader().catch((error) => {
    if (map?.get(key) === promise) map.delete(key);
    throw error;
  });
  map.set(key, promise);
  return promise;
}

export function consumePrefetch<T>(
  session: AccountSession,
  key: string,
  loader: () => Promise<T>,
): Promise<T> {
  const map = prefetchInflight.get(session);
  const existing = map?.get(key) as Promise<T> | undefined;
  if (existing) {
    map?.delete(key);
    return existing;
  }
  return loader();
}

export function readSessionCacheEntry<T>(
  session: AccountSession,
  key: string,
  options?: { ttlMs?: number; version?: string },
): SessionCacheEntry<T> | null {
  if (!session.token || session.signal.aborted) return null;
  const prefix = accountPrefix(session.baseUrl, session.token);
  const threshold = clearedThreshold(prefix);
  const map = memoryCache.get(session);
  const cached = map?.get(key);
  if (cached) {
    if (cached.seq < threshold) {
      map?.delete(key);
    } else {
      const versionChanged =
        options?.version !== undefined && cached.version !== options.version;
      const expired =
        options?.ttlMs !== undefined &&
        Date.now() - cached.updatedAt > options.ttlMs;
      return {
        value: cached.value as T,
        updatedAt: cached.updatedAt,
        stale: cached.stale || versionChanged || expired,
      };
    }
  }
  const fullKey = `${prefix}${key}`;
  try {
    const raw = sessionStorage.getItem(fullKey);
    if (!raw) return null;
    const value = JSON.parse(raw) as T;
    // Hydrate memory cache from sessionStorage once; treat hydrated value as stale for SWR.
    sessionMemory(session).set(key, {
      value,
      updatedAt: 0,
      seq: clearSeq,
      stale: true,
      version: options?.version,
    });
    return { value, updatedAt: 0, stale: true };
  } catch {
    return null;
  }
}

export function readSessionCache<T>(
  session: AccountSession,
  key: string,
): T | null {
  return readSessionCacheEntry<T>(session, key)?.value ?? null;
}

export function writeSessionCache<T>(
  session: AccountSession,
  key: string,
  value: T,
  options?: { persist?: CachePersistMode; version?: string },
): void {
  if (!session.token || session.signal.aborted) return;
  const prefix = accountPrefix(session.baseUrl, session.token);
  const fullKey = `${prefix}${key}`;
  const writeSeq = clearSeq;
  sessionMemory(session).set(key, {
    value,
    updatedAt: Date.now(),
    seq: writeSeq,
    stale: false,
    version: options?.version,
  });
  const persist = options?.persist ?? "sync";
  cancelPendingWrite(fullKey);
  if (persist === "memory") return;
  if (persist === "sync") {
    try {
      sessionStorage.setItem(fullKey, JSON.stringify(value));
    } catch {
      /* Ignore quota or restricted storage errors. */
    }
    return;
  }
  const entry = {
    prefix,
    cancel: () => {},
  };
  entry.cancel = scheduleIdle(() => {
    if (pendingStorageWrites.get(fullKey) !== entry) return;
    pendingStorageWrites.delete(fullKey);
    if (session.signal.aborted || writeSeq < clearedThreshold(prefix)) return;
    try {
      sessionStorage.setItem(fullKey, JSON.stringify(value));
    } catch {
      /* Ignore quota or restricted storage errors. */
    }
  });
  pendingStorageWrites.set(fullKey, entry);
}

export function invalidateSessionCache(
  session: AccountSession,
  predicate?: string | ((key: string) => boolean),
): void {
  const map = memoryCache.get(session);
  if (!map) return;
  if (typeof predicate === "string") {
    const entry = map.get(predicate);
    if (entry) entry.stale = true;
    return;
  }
  for (const [key, entry] of map) {
    if (!predicate || predicate(key)) entry.stale = true;
  }
}

export function fetchSessionCache<T>(
  session: AccountSession,
  key: string,
  loader: () => Promise<T>,
  options?: {
    persist?: CachePersistMode;
    version?: string;
    usePrefetch?: boolean;
  },
): Promise<T> {
  if (!session.token) {
    return options?.usePrefetch
      ? consumePrefetch(session, key, loader)
      : loader();
  }
  let map = fetchInflight.get(session);
  if (!map) {
    map = new Map();
    fetchInflight.set(session, map);
  }
  const existing = map.get(key) as Promise<T> | undefined;
  if (existing) return existing;

  const source = options?.usePrefetch
    ? consumePrefetch(session, key, loader)
    : loader();
  const promise = source
    .then((value) => {
      if (!session.signal.aborted) {
        writeSessionCache(session, key, value, {
          persist: options?.persist ?? "memory",
          version: options?.version,
        });
      }
      return value;
    })
    .finally(() => {
      if (map?.get(key) === promise) map.delete(key);
    });
  map.set(key, promise);
  return promise;
}

export function clearSessionCacheForToken(
  baseUrl: string,
  token?: string,
): void {
  clearSeq += 1;
  const prefix = token ? accountPrefix(baseUrl, token) : CACHE_PREFIX;
  if (token) prefixClearedAt.set(prefix, clearSeq);
  else globalClearedAt = clearSeq;
  for (const [fullKey, pending] of Array.from(pendingStorageWrites.entries())) {
    if (pending.prefix.startsWith(prefix)) {
      pending.cancel();
      pendingStorageWrites.delete(fullKey);
    }
  }
  try {
    const toRemove: string[] = [];
    for (let i = 0; i < sessionStorage.length; i += 1) {
      const k = sessionStorage.key(i);
      if (k && k.startsWith(prefix)) toRemove.push(k);
    }
    for (const k of toRemove) sessionStorage.removeItem(k);
  } catch {
    /* Ignore restricted storage errors. */
  }
}
