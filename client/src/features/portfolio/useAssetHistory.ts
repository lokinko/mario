import { useEffect, useRef, useState } from "react";
import { getDailyAssets } from "../../api/portfolio";
import type { DailyHistory, Snapshot } from "../../types/user";
import { SERVER_DATA_UPDATED, DATA_SAVED } from "../../lib/syncEvents";
import { currentSession } from "../../lib/webSession";
import {
  fetchSessionCache,
  invalidateSessionCache,
  readSessionCacheEntry,
} from "../../lib/sessionCache";

const DAILY_ASSETS_CACHE_KEY = "portfolio:dailyAssets:latest";

export function useAssetHistory(
  snapshot: Snapshot,
  options: { active?: boolean; dataRevision?: number } = {},
) {
  const { active = true, dataRevision = 0 } = options;
  const [session] = useState(currentSession);
  const version = `${snapshot.updatedAt ?? ""}:${dataRevision}`;
  const [history, setHistory] = useState<DailyHistory | undefined>(
    () =>
      readSessionCacheEntry<DailyHistory>(session, DAILY_ASSETS_CACHE_KEY, {
        version,
      })?.value,
  );
  const [refresh, setRefresh] = useState(0);
  const request = useRef(0);
  const loadedVersionRef = useRef<string | null>(
    (() => {
      const entry = readSessionCacheEntry<DailyHistory>(
        session,
        DAILY_ASSETS_CACHE_KEY,
        { version },
      );
      return entry && !entry.stale ? version : null;
    })(),
  );
  const staleRef = useRef(false);

  useEffect(() => {
    const wake = () => {
      invalidateSessionCache(session, DAILY_ASSETS_CACHE_KEY);
      staleRef.current = true;
      setRefresh((v) => v + 1);
    };
    window.addEventListener(DATA_SAVED, wake);
    window.addEventListener(SERVER_DATA_UPDATED, wake);
    return () => {
      window.removeEventListener(DATA_SAVED, wake);
      window.removeEventListener(SERVER_DATA_UPDATED, wake);
    };
  }, [session]);

  useEffect(() => {
    if (!active) return;
    const cached = readSessionCacheEntry<DailyHistory>(
      session,
      DAILY_ASSETS_CACHE_KEY,
      { version },
    );
    if (cached && !cached.stale && !staleRef.current) {
      setHistory(cached.value);
      loadedVersionRef.current = version;
      return;
    }
    if (loadedVersionRef.current === version && !staleRef.current) return;
    const current = ++request.current;
    fetchSessionCache(
      session,
      DAILY_ASSETS_CACHE_KEY,
      () => getDailyAssets({ limit: 1 }),
      { persist: "memory", version },
    )
      .then((data) => {
        if (current === request.current) {
          loadedVersionRef.current = version;
          staleRef.current = false;
          setHistory(data);
        }
      })
      .catch(() => {});
    return () => {
      request.current++;
    };
  }, [active, version, refresh, session]);
  return history;
}
