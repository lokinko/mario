import { useEffect, useState, type CSSProperties, type ReactNode } from "react";
import * as WatchApi from "../../api/watch";
import { Act, Callout, Drawer } from "../../components/ui";
import { formatAmount } from "../../lib/format";
import type { Snapshot } from "../../types/user";
import { FundamentalEvidence } from "./FundamentalEvidence";
import { gridDividend } from "./gridDraft";
import {
  bandRuleLabel,
  canonical,
  checks,
  distance,
  dataWarning,
  gapLabel,
  number,
  referenceLabels,
  statuses,
} from "./presentation";
import { WatchGrid, WatchGridEditor } from "./WatchGrid";
import { WatchTrends } from "./WatchTrends";
const TRADE_KIND = {
  buy: "买入",
  sell: "卖出",
  dividend: "分红",
  expire: "到期",
};
function useWatchDetail<T extends WatchApi.WatchMarketRow>(
  summary: T,
  symbol: string,
  load: (s: string, signal?: AbortSignal) => Promise<T>,
) {
  const [attempt, setAttempt] = useState(0),
    [result, setResult] = useState<{
      summary: T;
      attempt: number;
      detail?: T;
      error?: string;
    } | null>(null);
  useEffect(() => {
    const ctrl = new AbortController();
    void load(symbol, ctrl.signal).then(
      (detail) =>
        !ctrl.signal.aborted && setResult({ summary, attempt, detail }),
      (error: unknown) =>
        !ctrl.signal.aborted &&
        setResult({ summary, attempt, error: String(error) }),
    );
    return () => ctrl.abort();
  }, [summary, symbol, load, attempt]);
  const cur =
    result?.summary === summary && result.attempt === attempt ? result : null;
  return {
    row: cur?.detail ?? summary,
    loading: !cur,
    error: cur?.error ?? "",
    retry: () => setAttempt((v) => v + 1),
  };
}
function BandTrack(p: {
  label: string;
  band: WatchApi.Band | null | undefined;
  price: number | null | undefined;
  rule: WatchApi.BandRule;
}) {
  const { label, band, price, rule } = p;
  if (!(
    band &&
    price != null &&
    price > 0 &&
    band.middle > 0 &&
    band[rule.reference] > 0 &&
    band.upper >= band.middle &&
    band.middle >= band.lower
  ))
    return (
      <div className="watch-band watch-band-empty">
        <strong>{label} BOLL</strong>
        <span>轨道资料待补齐</span>
      </div>
    );
  const refLabel = referenceLabels[rule.reference],
    ref = band[rule.reference],
    off = rule.offsetBps / 10000,
    target = ref * (1 + off),
    zLo =
      rule.mode === "near"
        ? ref * (1 - off)
        : rule.mode === "at_or_below"
          ? Math.min(band.lower, price, target)
          : target,
    zHi =
      rule.mode === "near" || rule.mode === "at_or_below"
        ? target
        : Math.max(band.upper, price, target),
    lo = Math.min(band.lower, zLo, price, target),
    hi = Math.max(band.upper, zHi, price, target),
    w = Math.max(hi - lo, band.middle * 0.04),
    pos = (v: number) => 4 + Math.max(0, Math.min(1, (v - lo) / w)) * 92;
  const style = {
    "--lower": `${pos(band.lower)}%`,
    "--middle": `${pos(band.middle)}%`,
    "--upper": `${pos(band.upper)}%`,
    "--price": `${pos(price)}%`,
    "--zone-start": `${pos(zLo)}%`,
    "--zone-width": `${pos(zHi) - pos(zLo)}%`,
  } as CSSProperties;
  return (
    <div className={`watch-band ${band.matchesRule ? "near" : ""}`}>
      <div className="watch-band-title">
        <strong>{label} BOLL</strong>
        <span>
          距{refLabel} <b>{distance(band.distancePct)}</b>
        </span>
      </div>
      <div
        className="watch-band-track"
        style={style}
        role="img"
        aria-label={`${label}下轨 ${number(band.lower)}，中轨 ${number(band.middle)}，上轨 ${number(band.upper)}，收盘 ${number(price)}；距${refLabel} ${distance(band.distancePct)}`}
      >
        <span className="watch-band-zone" />
        <i className="lower" />
        <i className="middle" />
        <i className="upper" />
        <b className="price" />
      </div>
      <div className="watch-band-labels">
        <span>下 {number(band.lower)}</span>
        <span>中 {number(band.middle)}</span>
        <span>上 {number(band.upper)}</span>
      </div>
    </div>
  );
}
function WatchEvidence({
  row,
  rules,
  children,
  loading = false,
  detailError = "",
  onReadRetry,
}: {
  row: WatchApi.WatchMarketRow;
  rules: WatchApi.WatchRules;
  children?: ReactNode;
  loading?: boolean;
  detailError?: string;
  onReadRetry?: () => void;
}) {
  const minYield = rules.minYieldBps / 100,
    { latest } = row,
    vals = checks(row),
    hist = latest?.dividendHistory,
    events = hist?.events ?? latest?.dividendEvents ?? [],
    covered =
      hist && latest?.dividendBasis && latest.dividendBasis.asOf >= hist.end;
  return (
    <>
      {dataWarning(row) && !row.refreshFailed && (
        <Callout tone="warning">{dataWarning(row)}</Callout>
      )}
      <div className="watch-metrics">
        <div>
          <span>收盘价 · {latest?.observedOn ?? "—"}</span>
          <strong>{number(latest?.price)}</strong>
        </div>
        <div>
          <span>TTM 税前股息率</span>
          <strong>{number(latest?.yieldPct, "%")}</strong>
        </div>
        <div>
          <span>TTM 每股分红 / 元</span>
          <strong>{latest?.dividendPerShare ?? "—"}</strong>
        </div>
      </div>
      <div className="watch-checks" aria-label="三项观察条件">
        {[
          `股息 ≥${minYield}%`,
          `日线${bandRuleLabel(rules.daily)}`,
          `周线${bandRuleLabel(rules.weekly)}`,
        ].map((label, i) => (
          <span key={label} className={vals[i] === true ? "met" : ""}>
            <b aria-hidden="true">
              {vals[i] == null ? "?" : vals[i] ? "✓" : "·"}
            </b>
            {label}
            <span className="sr-only">
              {vals[i] == null ? "未知" : vals[i] ? "满足" : "未满足"}
            </span>
          </span>
        ))}
      </div>
      {gapLabel(row) && (
        <p className="watch-gap">
          {gapLabel(row)}（按当日分红和 BOLL 轨道静态计算）
        </p>
      )}
      <div className="watch-bands">
        <BandTrack
          label="日线"
          band={latest?.daily}
          price={latest?.price}
          rule={rules.daily}
        />
        <BandTrack
          label="周线"
          band={latest?.weekly}
          price={latest?.price}
          rule={rules.weekly}
        />
      </div>
      <FundamentalEvidence screen={row.screen} loading={loading} />
      {loading ? (
        <p role="status">正在读取完整观察资料…</p>
      ) : detailError ? (
        <Callout
          tone="danger"
          action={<Act on={onReadRetry}>重新读取详情</Act>}
        >
          {detailError}
        </Callout>
      ) : (
        <WatchTrends key={latest?.symbol} latest={latest} />
      )}
      <section className="watch-yield-grid" aria-label="股息率参考价格">
        <div className="watch-section-title">
          <strong>股息率参考价</strong>
          <span>按每股分红计算，向下取整至分</span>
        </div>
        {row.dividendPrices.length ? (
          <div className="watch-price-cells">
            {row.dividendPrices.map((pt) => (
              <div
                key={pt.yieldPct}
                className={`${pt.yieldPct === minYield ? "threshold" : ""} ${pt.reached ? "reached" : ""}`}
              >
                <span>
                  {pt.yieldPct}%
                  {pt.yieldPct === minYield && <small>观察门槛</small>}
                </span>
                <strong>¥{formatAmount(pt.price)}</strong>
                <small>
                  {pt.reached
                    ? "股息条件已满足"
                    : pt.changePct == null
                      ? "待取得收盘价"
                      : `距参考价 ${distance(pt.changePct)}`}
                </small>
              </div>
            ))}
          </div>
        ) : (
          <p>暂无可用参考价：需要有效且为正的 TTM 每股分红。</p>
        )}
      </section>
      {children}
      {!loading && !detailError && (
        <section className="watch-detail-section">
          <h3>{hist ? "近三年已实施分红" : "TTM 已实施分红"}</h3>
          {events.length ? (
            <div className="table-scroll">
              <table
                className="watch-events"
                aria-label={
                  hist ? "近三年已实施分红事件" : "TTM 窗口已实施分红事件"
                }
              >
                <thead>
                  <tr>
                    {[
                      "除息日",
                      "报告期",
                      "每十股派现 / 元",
                      "每十股送股",
                      "每十股转增",
                      "TTM 窗口",
                    ].map((h) => (
                      <th key={h}>{h}</th>
                    ))}
                  </tr>
                </thead>
                <tbody>
                  {[...events]
                    .sort(
                      (a, b) =>
                        b.exDate.localeCompare(a.exDate) ||
                        (b.reportDate ?? "").localeCompare(a.reportDate ?? ""),
                    )
                    .map((ev, i) => (
                      <tr key={`${ev.exDate}-${ev.reportDate ?? i}`}>
                        <td>除息日 {ev.exDate}</td>
                        <td>
                          {ev.reportDate ? `报告期 ${ev.reportDate}` : "—"}
                        </td>
                        <td>{ev.cashPerTen}</td>
                        <td>{ev.bonusPerTen}</td>
                        <td>{ev.transferPerTen}</td>
                        <td>
                          {latest?.dividendEvents.some(
                            (e) =>
                              e.exDate === ev.exDate &&
                              e.reportDate === ev.reportDate,
                          )
                            ? "计入"
                            : "—"}
                        </td>
                      </tr>
                    ))}
                </tbody>
              </table>
            </div>
          ) : (
            <p className="watch-meta">
              {covered
                ? "近三年没有已实施的分红方案。"
                : "暂无可展示的分红事件。"}
            </p>
          )}
        </section>
      )}
    </>
  );
}
export function WatchCatalogDetails(p: {
  row: WatchApi.CatalogRow;
  rules: WatchApi.WatchRules;
  busy: boolean;
  error: string;
  joined: boolean;
  canAdd: boolean;
  onClose: () => void;
  onAdd: () => void;
}) {
  const d = useWatchDetail(
      p.row,
      p.row.company.symbol,
      WatchApi.getWatchCatalogDetail,
    ),
    row = d.row;
  return (
    <Drawer
      title={row.company.name}
      subtitle={row.company.symbol}
      onClose={p.onClose}
      busy={p.busy}
      size="xl"
    >
      <div className="watch-detail-body">
        {p.error && <Callout tone="danger">{p.error}</Callout>}
        {row.refreshFailed && (
          <Callout tone="warning">{dataWarning(row)}</Callout>
        )}
        <WatchEvidence
          row={row}
          rules={row.latest?.rules ?? p.rules}
          loading={d.loading}
          detailError={d.error}
          onReadRetry={d.retry}
        />
        {row.company.symbol.endsWith(".BJ") ? (
          <p>北交所股票仅收录在公司目录，暂不支持行情观察和加入自选。</p>
        ) : (
          !p.joined && (
            <>
              <div className="watch-actions">
                <Act c="primary" d={p.busy || !p.canAdd} on={p.onAdd}>
                  加入自选
                </Act>
              </div>
              {!p.canAdd && !p.error && (
                <p>自选已达 50 家，请先在自选中移除公司后再添加。</p>
              )}
            </>
          )
        )}
      </div>
    </Drawer>
  );
}
export function WatchDetails(p: {
  row: WatchApi.WatchRow;
  snapshot: Snapshot;
  rules: WatchApi.WatchRules;
  busy: boolean;
  error: string;
  onClose: () => void;
  onGridEdited: () => void;
  onGridClosed: () => void;
  onGridSave: (plan: WatchApi.WatchGridPlan | null) => Promise<boolean>;
  onEdit: () => void;
  onRemove: () => void;
  onRetry: () => void;
}) {
  const d = useWatchDetail(p.row, p.row.entry.symbol, WatchApi.getWatchDetail),
    row = d.row,
    { entry, latest } = row,
    [editingGrid, setEditingGrid] = useState(false);
  const closeGrid = () => (setEditingGrid(false), p.onGridClosed());
  const related = p.snapshot.holdings.filter(
      (h) => canonical(h.symbol) === entry.symbol,
    ),
    ids = new Set(related.map((h) => h.id)),
    trades = (p.snapshot.holdingTrades ?? [])
      .filter((t) => ids.has(t.holdingId))
      .sort(
        (a, b) =>
          b.occurredOn.localeCompare(a.occurredOn) || b.sequence - a.sequence,
      )
      .slice(0, 5);
  return (
    <Drawer
      title={editingGrid ? "股息网格" : entry.name}
      subtitle={
        editingGrid
          ? `${entry.name} · ${entry.symbol}`
          : `${entry.symbol} · ${dataWarning(row) || (latest && statuses[latest.status])}`
      }
      onClose={() => (editingGrid && p.onGridClosed(), p.onClose())}
      busy={p.busy}
      size="xl"
    >
      <div className="watch-detail-body">
        {p.error && <Callout tone="danger">{p.error}</Callout>}
        {editingGrid ? (
          <WatchGridEditor
            plan={entry.gridPlan}
            dividend={gridDividend(row)}
            close={latest?.price ?? null}
            busy={p.busy}
            onEdited={p.onGridEdited}
            onCancel={closeGrid}
            onSave={async (plan) => {
              if (!(await p.onGridSave(plan))) return false;
              closeGrid();
              return true;
            }}
          />
        ) : (
          <>
            {row.refreshFailed && (
              <Callout
                tone="warning"
                action={
                  <Act c="text-button" d={p.busy} on={p.onRetry}>
                    重新检查数据
                  </Act>
                }
              >
                {latest
                  ? `本次来源读取失败，保留 ${latest.observedOn} 的观察结果。`
                  : "本次来源读取失败，尚无可用的观察结果。"}
              </Callout>
            )}
            <WatchEvidence
              row={row}
              rules={row.latest?.rules ?? p.rules}
              loading={d.loading}
              detailError={d.error}
              onReadRetry={d.retry}
            >
              <WatchGrid row={row} onEdit={() => setEditingGrid(true)} />
            </WatchEvidence>
            {entry.thesis && (
              <section className="watch-detail-section">
                <h3>关注理由</h3>
                <p className="watch-thesis">{entry.thesis}</p>
              </section>
            )}
            <section className="watch-detail-section">
              <h3>已有持仓与最近交易</h3>
              {related.map((h) => (
                <p key={h.id}>
                  {h.name} · 数量{" "}
                  {p.snapshot.accounting?.holdings[h.id]?.quantity ??
                    h.quantity ??
                    "—"}{" "}
                  · 成本{" "}
                  {p.snapshot.accounting?.holdings[h.id]?.costBasis ?? "—"}{" "}
                  {h.currency}
                </p>
              ))}
              {!trades.length ? (
                <p>没有关联的已录入交易。</p>
              ) : (
                <ul className="watch-trades">
                  {trades.map((t) => (
                    <li key={t.id}>
                      {t.occurredOn} · {t.account} · {TRADE_KIND[t.kind]} ·
                      成交金额 {t.grossAmount} {t.currency}
                      {t.kind === "buy" || t.kind === "sell"
                        ? ` · 原始成交价 ${t.price}`
                        : ""}
                    </li>
                  ))}
                </ul>
              )}
            </section>
            <div className="watch-actions">
              <Act c="secondary" d={p.busy} on={p.onEdit}>
                编辑观察资料
              </Act>
              <Act c="text-button danger" d={p.busy} on={p.onRemove}>
                移出观察名单
              </Act>
            </div>
          </>
        )}
      </div>
    </Drawer>
  );
}
