<<<<<<< HEAD
import { useEffect, useRef, useState } from "react";
import {
  getDailyAssets,
  getDividendIncome,
  type DividendIncome,
} from "../../api/portfolio";
import { Act, Badge, Callout, Card, Money } from "../../components/ui";
import {
  formatAmount,
  formatMoney,
  formatNumber,
  formatPercent,
  formatSigned,
} from "../../lib/format";
import { DATA_SAVED, SERVER_DATA_UPDATED } from "../../lib/syncEvents";
import type { DailyHistory, DataIssue, Snapshot } from "../../types/user";
const metricLabels = {
  value: "持仓市值",
  cost: "持仓成本",
  unrealized: "浮动盈亏",
  realized: "已结算盈亏",
} as const;
const overviewMetrics = ["value", "cost", "unrealized", "realized"] as const;
export function InvestmentOverview({
  baseCurrency = "CNY",
  cash = false,
  accounting,
}: {
  baseCurrency?: string;
  cash?: boolean;
  accounting?: Snapshot["accounting"];
}) {
  if (!accounting)
    return (
      <section aria-label={cash ? "现金概览" : "投资持仓概览"}>
        <Callout tone="danger">缺少精确会计数据，请刷新页面。</Callout>
      </section>
    );
  const totals = cash ? accounting.cash : accounting.investments,
    metrics = cash ? (["value"] as const) : overviewMetrics,
    totalAssets =
      accounting.totalValue != null && Number(accounting.totalValue) > 0
        ? Number(accounting.totalValue)
        : null;
  return (
    <section
      className={`investment-overview${cash ? " cash-overview" : ""}`}
      aria-label={cash ? "现金概览" : "投资持仓概览"}
    >
      <div className="investment-overview-grid">
        {metrics.map((k) => {
          const pnl = k === "unrealized" || k === "realized",
            val = totals[k].value,
            ratio =
              !cash && pnl && val != null && totalAssets != null
                ? (Number(val) / totalAssets) * 100
                : null;
          return (
            <Card key={k} size="small" className="portfolio-metric-card">
              <article className={`investment-overview-metric metric-${k}`}>
                <span>
                  {cash ? "存款与现金" : metricLabels[k]}{" "}
                  <small>{baseCurrency}</small>
                </span>
                <Money
                  as="strong"
                  className={`num ${pnl ? (Number(val) === 0 ? "" : Number(val) > 0 ? "gain" : "loss") : ""}`}
                >
                  {val == null
                    ? "—"
                    : pnl
                      ? formatSigned(val, (v) => formatMoney(v, baseCurrency))
                      : formatMoney(val, baseCurrency)}
                </Money>
                {ratio != null && (
                  <small className="investment-metric-ratio">
                    占总资产 <span className="num">{formatPercent(ratio)}</span>
                  </small>
                )}
                {totals[k].missing > 0 && (
                  <span className="metric-missing">
                    <Badge>待补 {totals[k].missing}</Badge>
                  </span>
                )}
              </article>
            </Card>
          );
        })}
      </div>
    </section>
  );
}
=======
import { Money } from "../../components/AmountPrivacy";
import { useEffect, useRef, useState } from "react";
import { getDividendIncome, type DividendIncome } from "../../api/portfolio";
import type { DataIssue, DailyHistory, Snapshot } from "../../types/user";
import { formatAmount, formatMoney, formatNumber } from "../../lib/format";
import { DATA_SAVED, SERVER_DATA_UPDATED } from "../../lib/syncEvents";
import { currentSession } from "../../lib/webSession";
import {
  fetchSessionCache,
  invalidateSessionCache,
  readSessionCacheEntry,
} from "../../lib/sessionCache";
import {
  loadDividendIncome,
  readCachedDividendIncome,
} from "./portfolioMetricsCache";

const DIVIDENDS_CACHE_KEY = "portfolio:dividends";
const currencySymbols = new Map<string, string>();

function dividendVersion(snapshot: Snapshot, dataRevision: number): string {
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

function currencySymbol(currency: string): string {
  const cached = currencySymbols.get(currency);
  if (cached) return cached;
  const resolved =
    new Intl.NumberFormat("zh-CN", { style: "currency", currency })
      .formatToParts(0)
      .find((p) => p.type === "currency")?.value ?? currency;
  currencySymbols.set(currency, resolved);
  return resolved;
}

>>>>>>> main
export function AssetOverview({
  snapshot,
  onLocateIssue,
  issuesDisabled = false,
  active = true,
  dataRevision = 0,
}: {
  snapshot: Snapshot;
  onLocateIssue?: (issue: DataIssue) => void;
  issuesDisabled?: boolean;
<<<<<<< HEAD
}) {
  const [history, setHistory] = useState<DailyHistory>(),
    [refresh, setRefresh] = useState(0),
    [dividends, setDividends] = useState<DividendIncome | null>(null),
    req = useRef(0);
  useEffect(() => {
    const wake = () => setRefresh((v) => v + 1);
    window.addEventListener(DATA_SAVED, wake);
    window.addEventListener(SERVER_DATA_UPDATED, wake);
    return () => {
      window.removeEventListener(DATA_SAVED, wake);
      window.removeEventListener(SERVER_DATA_UPDATED, wake);
    };
  }, []);
  useEffect(() => {
    const cur = ++req.current;
    getDailyAssets({ limit: 1 })
      .then((d) => cur === req.current && setHistory(d))
      .catch(() => {});
    return () => {
      req.current++;
    };
  }, [snapshot.updatedAt, refresh]);
  useEffect(() => {
    let active = true;
    getDividendIncome()
      .then((d) => active && setDividends(d))
      .catch(() => active && setDividends(null));
    return () => {
      active = false;
    };
  }, [snapshot]);
  const latest = snapshot.valuationStatus.comparable
      ? history?.records[0]
      : undefined,
    currency = latest?.baseCurrency ?? snapshot.profile.baseCurrency,
    total = !snapshot.valuationStatus.comparable
      ? null
      : latest
        ? (latest.exactTotalAssets ?? latest.totalAssets)
        : snapshot.accounting?.totalValue,
    cashValue = snapshot.accounting?.cash.value.value ?? null,
    ratioDen =
      snapshot.accounting?.totalValue &&
      Number(snapshot.accounting.totalValue) > 0
        ? Number(snapshot.accounting.totalValue)
        : total && Number(total) > 0
          ? Number(total)
          : null,
    cashPct =
      cashValue != null && ratioDen != null
        ? formatNumber((Number(cashValue) / ratioDen) * 100, 2, true)
        : null,
    divNote = dividends
      ? [
          `按买卖记录与 ${dividends.since} 后的除权日推算`,
          dividends.missing.length
            ? `${dividends.missing.join("、")}未计入`
            : "",
        ]
          .filter(Boolean)
          .join(" · ")
      : undefined,
    symbol =
      new Intl.NumberFormat("zh-CN", { style: "currency", currency })
        .formatToParts(0)
        .find((p) => p.type === "currency")?.value ?? currency;
  return (
    <section className="portfolio-summary" aria-label="资产总览">
      <Card size="small">
        <div className="asset-overview">
          <div className="hero-main">
            <span className="metric-label">总资产（{currency}）</span>
            <div className="hero-amount">
              <span className="currency-symbol">{symbol}</span>
              <Money as="strong" className="num">
                {total == null ? "—" : formatAmount(total, currency)}
              </Money>
            </div>
            {latest && latest.liabilities > 0 && (
              <p className="hero-net">
                净资产{" "}
                <Money className="num">
                  {latest.netAssets == null
                    ? "—"
                    : formatMoney(
                        latest.exactNetAssets ?? latest.netAssets,
                        currency,
                      )}
                </Money>
                {" · "}已扣负债{" "}
                <Money className="num">
                  {formatMoney(
                    latest.exactLiabilities ?? latest.liabilities,
                    currency,
                  )}
                </Money>
              </p>
            )}
          </div>
          <div className="hero-changes">
            <div title={divNote}>
              <span className="metric-label">近 12 个月分红（税前）</span>
              <Money as="strong" className="num">
                {dividends == null
=======
  history?: DailyHistory;
  active?: boolean;
  dataRevision?: number;
}) {
  const latest = snapshot.valuationStatus.comparable
    ? history?.records[0]
    : undefined;
  const [session] = useState(currentSession);
  const version = dividendVersion(snapshot, dataRevision);
  const snapshotRef = useRef(snapshot);
  snapshotRef.current = snapshot;
  const [dividends, setDividends] = useState<DividendIncome | null>(
    () =>
      readSessionCacheEntry<DividendIncome>(session, DIVIDENDS_CACHE_KEY, {
        version,
      })?.value ?? readCachedDividendIncome(snapshot),
  );
  const [refresh, setRefresh] = useState(0);
  const loadedVersionRef = useRef<string | null>(
    (() => {
      const entry = readSessionCacheEntry<DividendIncome>(
        session,
        DIVIDENDS_CACHE_KEY,
        { version },
      );
      if (entry) return entry.stale ? null : version;
      return readCachedDividendIncome(snapshot) !== null ? version : null;
    })(),
  );
  const staleRef = useRef(false);
  const prevDataRevisionRef = useRef(dataRevision);

  useEffect(() => {
    const wake = () => {
      invalidateSessionCache(session, DIVIDENDS_CACHE_KEY);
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
    const sessionEntry = readSessionCacheEntry<DividendIncome>(
      session,
      DIVIDENDS_CACHE_KEY,
      { version },
    );
    const metricsCached = readCachedDividendIncome(currentSnapshot);
    const freshValue =
      sessionEntry !== null
        ? sessionEntry.stale
          ? null
          : sessionEntry.value
        : metricsCached;
    if (freshValue !== null && !staleRef.current && !revisionChanged) {
      setDividends(freshValue);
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
      ? getDividendIncome
      : () => loadDividendIncome(currentSnapshot);
    fetchSessionCache(session, DIVIDENDS_CACHE_KEY, loader, {
      persist: "memory",
      version,
    })
      .then((next) => {
        if (mounted) {
          loadedVersionRef.current = version;
          staleRef.current = false;
          prevDataRevisionRef.current = dataRevision;
          setDividends(next);
        }
      })
      .catch(() => {
        if (mounted && !sessionEntry && metricsCached === null)
          setDividends(null);
      });
    return () => {
      mounted = false;
    };
  }, [active, version, dataRevision, refresh, session]);
  const currency = latest?.baseCurrency ?? snapshot.profile.baseCurrency;
  const total = !snapshot.valuationStatus.comparable
    ? null
    : latest
      ? (latest.exactTotalAssets ?? latest.totalAssets)
      : snapshot.accounting?.totalValue;
  const cashValue = snapshot.accounting?.cash.value.value ?? null;
  const totalForRatio =
    snapshot.accounting?.totalValue != null &&
    Number(snapshot.accounting.totalValue) > 0
      ? Number(snapshot.accounting.totalValue)
      : total != null && Number(total) > 0
        ? Number(total)
        : null;
  const cashPct =
    cashValue != null && totalForRatio != null
      ? formatNumber((Number(cashValue) / totalForRatio) * 100, 2, true)
      : null;
  const dividendNote = dividends
    ? [
        `按买卖记录与 ${dividends.since} 后的除权日推算`,
        dividends.missing.length > 0
          ? `${dividends.missing.join("、")}未计入`
          : "",
      ]
        .filter(Boolean)
        .join(" · ")
    : undefined;
  const symbol = currencySymbol(currency);
  return (
    <section className="portfolio-summary" aria-label="资产总览">
      <div className="asset-overview">
        <div className="hero-main">
          <span className="metric-label">总资产（{currency}）</span>
          <div className="hero-amount">
            <span className="currency-symbol">{symbol}</span>
            <Money as="strong" className="num">
              {total == null ? "—" : formatAmount(total, currency)}
            </Money>
          </div>
          {latest && latest.liabilities > 0 && (
            <p className="hero-net">
              净资产{" "}
              <Money className="num">
                {latest.netAssets == null
>>>>>>> main
                  ? "—"
                  : formatMoney(
                      latest.exactNetAssets ?? latest.netAssets,
                      currency,
                    )}
              </Money>{" "}
              · 已扣负债{" "}
              <Money className="num">
                {formatMoney(
                  latest.exactLiabilities ?? latest.liabilities,
                  currency,
                )}
              </Money>
<<<<<<< HEAD
              {dividends?.assetsPct != null && (
                <small>占总资产 {dividends.assetsPct}%</small>
              )}
            </div>
            <div>
              <span className="metric-label">现金价值（{currency}）</span>
              <Money as="strong" className="num">
                {cashValue == null ? "—" : formatAmount(cashValue, currency)}
              </Money>
              {cashPct != null && <small>占总资产 {cashPct}%</small>}
            </div>
          </div>
          {snapshot.valuationStatus.issues.length > 0 && (
            <details className="hero-issues">
              <summary>
                {snapshot.valuationStatus.issues.length} 项需要处理
              </summary>
              {snapshot.valuationStatus.issues.map((issue) => (
                <Act
                  c="text-button"
                  key={`${issue.code}-${issue.holdingIds.join()}`}
                  d={issuesDisabled}
                  on={() => onLocateIssue?.(issue)}
                >
                  定位{" "}
                  {snapshot.holdings.find((h) =>
                    issue.holdingIds.includes(h.id),
                  )?.name ?? issue.currency}
                </Act>
              ))}
            </details>
=======
            </p>
>>>>>>> main
          )}
        </div>
        <div className="hero-changes">
          <div title={dividendNote}>
            <span className="metric-label">近 12 个月分红（税前）</span>
            <Money as="strong" className="num">
              {dividends == null
                ? "—"
                : formatAmount(dividends.value, dividends.baseCurrency)}
            </Money>
            {dividends?.assetsPct != null && (
              <small>占总资产 {dividends.assetsPct}%</small>
            )}
          </div>
          <div>
            <span className="metric-label">现金价值（{currency}）</span>
            <Money as="strong" className="num">
              {cashValue == null ? "—" : formatAmount(cashValue, currency)}
            </Money>
            {cashPct != null && <small>占总资产 {cashPct}%</small>}
          </div>
        </div>
        {snapshot.valuationStatus.issues.length > 0 && (
          <details className="hero-issues">
            <summary>
              {snapshot.valuationStatus.issues.length} 项需要处理
            </summary>
            {snapshot.valuationStatus.issues.map((issue) => (
              <button
                className="text-button"
                key={`${issue.code}-${issue.holdingIds.join()}`}
                disabled={issuesDisabled}
                onClick={() => onLocateIssue?.(issue)}
              >
                定位{" "}
                {snapshot.holdings.find((h) => issue.holdingIds.includes(h.id))
                  ?.name ?? issue.currency}
              </button>
            ))}
          </details>
        )}
      </div>
    </section>
  );
}
