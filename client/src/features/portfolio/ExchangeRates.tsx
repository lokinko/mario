import { ArrowLeftRight } from "lucide-react";
import { useEffect, useState } from "react";
import * as PortfolioApi from "../../api/portfolio";
import {
  Act,
  Badge,
  Button,
  Callout,
  DataStamp,
  Drawer,
  ExternalLink,
} from "../../components/ui";
import { formatNumber } from "../../lib/format";
import { useRequestGuard } from "../../lib/useRequestGuard";
import type { FxBook, Snapshot } from "../../types/user";
const currencies = ["CNY", "USD", "HKD", "EUR", "JPY", "GBP"],
  visibilityKey = "mario.exchange.visible-currencies";
function readVisibility(): Record<string, boolean> {
  try {
    const s: unknown = JSON.parse(localStorage.getItem(visibilityKey) ?? "{}");
    if (!s || typeof s !== "object" || Array.isArray(s)) return {};
    return Object.fromEntries(
      Object.entries(s).filter(
        ([c, v]) => /^[A-Z]{3}$/.test(c) && typeof v === "boolean",
      ),
    );
  } catch {
    return {};
  }
}
export function ExchangeRateAccess({
  snapshot,
  onUpdate,
}: {
  snapshot: Snapshot;
  onUpdate: (s: Snapshot) => void;
}) {
  const [open, setOpen] = useState(false),
    base = snapshot.profile.baseCurrency,
    used = [...new Set(snapshot.holdings.map((h) => h.currency))].filter(
      (c) => c !== base,
    ),
    rates = used
      .map((c) => {
        const r = snapshot.holdings.find((h) => h.currency === c)?.fxRateToBase;
        return `${c}/${base} ${r ? formatNumber(r, 4, true) : "待补"}`;
      })
      .join(" · ");
  return (
    <>
      <Button
        icon={<ArrowLeftRight size={15} />}
        aria-label="查看汇率"
        aria-expanded={open}
        title={rates || "汇率与原币核对"}
        onClick={() => setOpen(true)}
      >
        汇率
      </Button>
      {open && (
        <Drawer title="汇率" onClose={() => setOpen(false)}>
          <ExchangeRates
            baseCurrency={base}
            usedCurrencies={used}
            onUpdate={onUpdate}
          />
        </Drawer>
      )}
    </>
  );
}
export function ExchangeRates({
  baseCurrency,
  usedCurrencies = [],
  onUpdate,
}: {
  baseCurrency: string;
  usedCurrencies?: string[];
  onUpdate: (s: Snapshot) => void;
}) {
  const request = useRequestGuard(),
    [book, setBook] = useState<FxBook | null>(null),
    [busy, setBusy] = useState(false),
    [error, setError] = useState(""),
    [drafts, setDrafts] = useState<Record<string, string>>({}),
    [visibility, setVisibility] = useState(readVisibility);
  useEffect(() => {
    const isCurrent = request.begin();
    setBusy(true);
    setBook(null);
    setDrafts({});
    setError("");
    PortfolioApi.getFxSettings()
      .then((next) => isCurrent() && setBook(next))
      .catch((e) => isCurrent() && setError(String(e)))
      .finally(() => isCurrent() && setBusy(false));
    return () => request.invalidate();
  }, [baseCurrency, request]);
  const involved = new Set(usedCurrencies);
  const run = async (action: () => Promise<FxBook>) => {
    if (busy) return;
    const isCurrent = request.begin();
    setBusy(true);
    setError("");
    try {
      const next = await action();
      if (!isCurrent()) return;
      setBook(next);
      const snapshot = await PortfolioApi.getSnapshot();
      if (isCurrent()) onUpdate(snapshot);
    } catch (e) {
      if (isCurrent()) setError(String(e));
    } finally {
      if (isCurrent()) setBusy(false);
    }
  };
  const quoteOf = (c: string) =>
    book?.quotes.find(
      (q) => q.fromCurrency === c && q.toCurrency === baseCurrency,
    );
  const all = [
    ...new Set([
      ...currencies,
      ...usedCurrencies,
      ...(book?.quotes
        .filter((q) => q.toCurrency === baseCurrency)
        .map((q) => q.fromCurrency) ?? []),
      ...Object.keys(book?.manual ?? {}),
    ]),
  ].filter((c) => c !== baseCurrency);
  const hasForeign = all.some((c) => involved.has(c)),
    selected = all.filter(
      (c) =>
        visibility[c] ??
        Boolean(
          involved.has(c) || book?.manual[c] || (!hasForeign && quoteOf(c)),
        ),
    );
  const toggle = (c: string, v: boolean) => {
    const next = { ...visibility, [c]: v };
    setVisibility(next);
    try {
      localStorage.setItem(visibilityKey, JSON.stringify(next));
    } catch {}
  };
  const pair = (c: string) => (
    <span className="exchange-currency-pair">
      {c} <span aria-hidden="true">→</span> {baseCurrency}
    </span>
  );
  return (
    <section className="panel exchange-settings" aria-label="汇率设置">
      <div className="panel-title exchange-settings-heading">
        <div>
          <p className="exchange-settings-meta">基准币种 {baseCurrency}</p>
        </div>
        <Act
          c="secondary"
          d={busy}
          on={() => void run(PortfolioApi.refreshFxSettings)}
        >
          更新汇率
        </Act>
      </div>
      <fieldset className="exchange-currency-picker">
        <legend>展示币种</legend>
        <div>
          {all.map((c) => (
            <label key={c}>
              <input
                type="checkbox"
                checked={selected.includes(c)}
                onChange={(e) => toggle(c, e.target.checked)}
              />
              <span>{c}</span>
            </label>
          ))}
        </div>
      </fieldset>
      {error && <Callout tone="danger">{error}。输入已保留，可重试。</Callout>}
      {busy && <p role="status">正在更新汇率…</p>}
      {book && (
        <>
          {book.error && (
            <Callout tone="info">
              自动更新暂未成功，沿用上次可用值；没有可用值的币种暂停换算。
              {book.error}
            </Callout>
          )}
          {selected.length > 0 ? (
            <div className="exchange-rate-list">
              {selected.map((c) => {
                const manual = book.manual[c],
                  q = quoteOf(c),
                  val = manual?.rate ?? q?.rate,
                  txt = val == null ? "待更新" : formatNumber(val, 4, true);
                return (
                  <article
                    className="exchange-rate-card"
                    aria-label={`${c} 兑 ${baseCurrency} 汇率`}
                    key={c}
                  >
                    {pair(c)}
                    <strong
                      className="num"
                      aria-label={`1 ${c} = ${txt} ${baseCurrency}`}
                    >
                      {txt}
                    </strong>
                    <DataStamp
                      date={manual?.observedOn ?? q?.observedOn}
                      source={manual ? "手动汇率" : "ECB"}
                    />
                    {manual && <Badge>手动</Badge>}
                  </article>
                );
              })}
            </div>
          ) : (
            <p className="empty">勾选币种后显示汇率。</p>
          )}
          <details className="exchange-management">
            <summary>管理汇率</summary>
            <p className="exchange-settings-meta">
              最近检查：
              {book.checkedAt
                ? new Date(book.checkedAt * 1000).toLocaleString("zh-CN")
                : "尚未更新"}
            </p>
            <div className="exchange-management-list">
              {selected.map((c) => {
                const manual = book.manual[c],
                  q = quoteOf(c),
                  val = manual?.rate ?? q?.rate,
                  draft = drafts[c],
                  n = Number(draft),
                  valid = Boolean(
                    draft?.trim() && Number.isFinite(n) && n > 0 && n <= 1e9,
                  );
                return (
                  <article
                    className="exchange-management-row"
                    aria-label={`${c} 汇率管理`}
                    key={c}
                  >
                    <div className="exchange-card-heading">{pair(c)}</div>
                    <div className="exchange-card-quote">
                      <small>
                        {manual ? "手动汇率" : "自动 · ECB"} · 观察日{" "}
                        {manual?.observedOn ?? q?.observedOn ?? "暂无"}
                        {!manual && q && q.observedOn !== book.requestedOn
                          ? "（沿用最近工作日）"
                          : ""}
                      </small>
                    </div>
                    <details className="exchange-rate-editor">
                      <summary>修改汇率</summary>
                      <label>
                        <span>修改 {c} 汇率</span>
                        <input
                          type="number"
                          step="any"
                          min="0"
                          max="1000000000"
                          inputMode="decimal"
                          disabled={busy}
                          value={draft ?? ""}
                          placeholder={
                            val == null
                              ? "输入汇率"
                              : formatNumber(val, 4, true)
                          }
                          onChange={(e) =>
                            setDrafts({ ...drafts, [c]: e.target.value })
                          }
                        />
                      </label>
                      <div className="exchange-card-actions">
                        <Act
                          c="secondary"
                          d={busy || !valid}
                          on={() =>
                            void run(async () => {
                              const next = await PortfolioApi.setFxOverride(
                                c,
                                draft,
                              );
                              setDrafts(({ [c]: _, ...rest }) => rest);
                              return next;
                            })
                          }
                        >
                          保存修改
                        </Act>
                        {manual && (
                          <Act
                            c="text-button"
                            d={busy}
                            on={() =>
                              void run(() =>
                                PortfolioApi.setFxOverride(c, null),
                              )
                            }
                          >
                            恢复自动
                          </Act>
                        )}
                      </div>
                    </details>
                  </article>
                );
              })}
            </div>
            <p className="section-intro exchange-source-note">
              <ExternalLink
                href="https://www.ecb.europa.eu/stats/policy_and_exchange_rates/euro_reference_exchange_rates/html/index.en.html"
                target="_blank"
                rel="noreferrer"
              >
                ECB 汇率来源
              </ExternalLink>
            </p>
          </details>
        </>
      )}
    </section>
  );
}
