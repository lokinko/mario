<<<<<<< HEAD
import { Money, Segmented } from "../../components/ui";
import { useEffect, useState } from "react";
=======
import { Segmented } from "antd";
import { useEffect, useRef, useState } from "react";
import { Money } from "../../components/AmountPrivacy";
>>>>>>> main
import { getAllocation, type Allocation } from "../../api/portfolio";
import { formatAmount } from "../../lib/format";
import { DATA_SAVED, SERVER_DATA_UPDATED } from "../../lib/syncEvents";
import { currentSession } from "../../lib/webSession";
import {
  fetchSessionCache,
  invalidateSessionCache,
  readSessionCacheEntry,
} from "../../lib/sessionCache";
import type { Snapshot } from "../../types/user";
<<<<<<< HEAD
=======
import { loadAllocation, readCachedAllocation } from "./portfolioMetricsCache";

const ALLOCATION_CACHE_KEY = "portfolio:allocation";

function allocationVersion(snapshot: Snapshot, dataRevision: number): string {
  return [
    snapshot.updatedAt ?? "",
    dataRevision,
    snapshot.profile?.baseCurrency ?? "",
    snapshot.accounting?.totalValue ?? String(snapshot.totalValue ?? ""),
    Array.isArray(snapshot.holdings) ? snapshot.holdings.length : 0,
    Array.isArray(snapshot.cashBalances) ? snapshot.cashBalances.length : 0,
    Array.isArray(snapshot.holdingTrades) ? snapshot.holdingTrades.length : 0,
  ].join("\0");
}

>>>>>>> main
const colors = [
  "var(--info)",
  "var(--danger)",
  "var(--success)",
  "var(--warning)",
  "var(--accent)",
  "#9a7fb8",
  "#5f9ea0",
];
function arc(start: number, end: number) {
  const point = (pct: number) => {
    const angle = (2 * Math.PI * pct) / 100 - Math.PI / 2;
    return `${(50 + 40 * Math.cos(angle)).toFixed(3)} ${(50 + 40 * Math.sin(angle)).toFixed(3)}`;
  };
  return `M ${point(start)} A 40 40 0 ${end - start > 50 ? 1 : 0} 1 ${point(end)}`;
}
<<<<<<< HEAD
export function AllocationChart({ snapshot }: { snapshot: Snapshot }) {
=======

export function AllocationChart({
  snapshot,
  active = true,
  dataRevision = 0,
}: {
  snapshot: Snapshot;
  active?: boolean;
  dataRevision?: number;
}) {
  const [session] = useState(currentSession);
  const version = allocationVersion(snapshot, dataRevision);
  const snapshotRef = useRef(snapshot);
  snapshotRef.current = snapshot;
>>>>>>> main
  const [mode, setMode] = useState<"byIndustry" | "byClass">("byIndustry");
  const [allocation, setAllocation] = useState<Allocation | null>(
    () =>
      readSessionCacheEntry<Allocation>(session, ALLOCATION_CACHE_KEY, {
        version,
      })?.value ?? readCachedAllocation(snapshot),
  );
  const [refresh, setRefresh] = useState(0);
  const loadedVersionRef = useRef<string | null>(
    (() => {
      const entry = readSessionCacheEntry<Allocation>(
        session,
        ALLOCATION_CACHE_KEY,
        { version },
      );
      if (entry) return entry.stale ? null : version;
      return readCachedAllocation(snapshot) !== null ? version : null;
    })(),
  );
  const staleRef = useRef(false);
  const prevDataRevisionRef = useRef(dataRevision);

  useEffect(() => {
    const wake = () => {
      invalidateSessionCache(session, ALLOCATION_CACHE_KEY);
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
    const currentSnapshot = snapshotRef.current;
    const revisionChanged = prevDataRevisionRef.current !== dataRevision;
    const sessionEntry = readSessionCacheEntry<Allocation>(
      session,
      ALLOCATION_CACHE_KEY,
      { version },
    );
    const metricsCached = readCachedAllocation(currentSnapshot);
    const freshValue =
      sessionEntry !== null
        ? sessionEntry.stale
          ? null
          : sessionEntry.value
        : metricsCached;
    if (freshValue !== null && !staleRef.current && !revisionChanged) {
      setAllocation(freshValue);
      loadedVersionRef.current = version;
      return;
    }
    if (
      loadedVersionRef.current === version &&
      !staleRef.current &&
      !revisionChanged
    )
      return;
    let mounted = true;
    const bypassMetricsCache =
      (staleRef.current || Boolean(sessionEntry?.stale) || revisionChanged) &&
      metricsCached !== null;
    const loader = bypassMetricsCache
      ? getAllocation
      : () => loadAllocation(currentSnapshot);
    fetchSessionCache(session, ALLOCATION_CACHE_KEY, loader, {
      persist: "memory",
      version,
    })
      .then((next) => {
        if (mounted) {
          loadedVersionRef.current = version;
          staleRef.current = false;
          prevDataRevisionRef.current = dataRevision;
          setAllocation(next);
        }
      })
      .catch(() => {
        if (mounted && !sessionEntry && metricsCached === null)
          setAllocation(null);
      });
    return () => {
      mounted = false;
    };
  }, [active, version, dataRevision, refresh, session]);
  const slices = allocation?.[mode] ?? [];
  if (!allocation || !slices.length) return null;
  let cursor = 0;
  return (
    <section className="panel allocation-panel" aria-label="资产配置">
      <div className="allocation-header">
        <h2>资产配置</h2>
        <Segmented
          aria-label="资产配置维度"
          size="small"
          value={mode}
          options={[
            { value: "byIndustry", label: "行业" },
            { value: "byClass", label: "资产类别" },
          ]}
          onChange={(value) => setMode(value as typeof mode)}
        />
      </div>
      <div className="allocation-body">
        <svg
          className="allocation-chart"
          viewBox="0 0 100 100"
          role="img"
          aria-label={slices.map((s) => `${s.label} ${s.pct}%`).join("，")}
        >
          {slices.length === 1 ? (
            <circle
              cx="50"
              cy="50"
              r="40"
              fill="none"
              stroke={colors[0]}
              strokeWidth="16"
            />
          ) : (
            slices.map((slice, index) => {
              const start = cursor;
              cursor =
                index === slices.length - 1 ? 100 : start + Number(slice.pct);
              return (
                <path
                  key={slice.label}
                  d={arc(start, cursor)}
                  fill="none"
                  stroke={colors[index % colors.length]}
                  strokeWidth="16"
                />
              );
            })
          )}
        </svg>
        <ul className="allocation-legend">
          {slices.map((slice, index) => (
            <li key={slice.label}>
              <i
                style={{ background: colors[index % colors.length] }}
                aria-hidden="true"
              />
              <span>{slice.label}</span>
              <strong className="num">{slice.pct}%</strong>
              <Money className="num">
                {formatAmount(slice.value, allocation.baseCurrency)}
              </Money>
            </li>
          ))}
        </ul>
      </div>
      {allocation.missing > 0 && (
        <p className="allocation-note">
          {allocation.missing} 项缺少汇率或待处理，未计入。
        </p>
      )}
    </section>
  );
}
