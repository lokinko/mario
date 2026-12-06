import { Download, Plus, RefreshCw } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { refreshSecurityPrices } from "../../api/portfolio";
import {
  Act,
  Button,
  Callout,
  Drawer,
  EmptyState,
  Money,
  PageHeader,
  Tabs,
  Tag,
} from "../../components/ui";
import { localDateValue } from "../../lib/dates";
import { formatAmount } from "../../lib/format";
import type { DataIssue, Holding, Snapshot } from "../../types/user";
import { AllocationChart } from "./AllocationChart";
import { AssetAmountRow } from "./AssetAmountRow";
import { AssetEditor } from "./AssetEditor";
import { AssetOverview, InvestmentOverview } from "./AssetOverview";
import { ExchangeRateAccess, ExchangeRates } from "./ExchangeRates";
import { HoldingDetail } from "./HoldingDetail";
import { HoldingTrades } from "./HoldingTrades";
import { defaultHoldingFilters, HoldingsList } from "./HoldingsList";
import { PortfolioExportDrawer } from "./PortfolioExportDrawer";
import { ProfileForm } from "./ProfileForm";
import {
  mergeOptionAccounting,
  sortInvestmentHoldings,
  sumDecimalStrings,
} from "./holdingMetrics";
import { useHoldingRemoval } from "./useHoldingRemoval";
import "./portfolio.css";
function withExact(snapshot: Snapshot, h: Holding): Holding {
  const s = snapshot.accounting?.holdings[h.id];
  if (!s) return h;
  const { marketValue, costBasis, quantity, costPrice, currentPrice } = s;
  return {
    ...h,
    exactValues: { marketValue, costBasis, quantity, costPrice, currentPrice },
  };
}
export type FactsSection = "holdings" | "savings";
export function MyFacts(p: {
  section?: FactsSection;
  onSectionChange?: (section: FactsSection) => void;
  onSaved?: () => void;
  snapshot: Snapshot;
  onUpdate: (snapshot: Snapshot) => void;
  flash: (message: string) => void;
}) {
  const { snapshot, onUpdate, flash } = p;
  const [fxCurrency, setFxCurrency] = useState<string | null>(null),
    [issueTarget, setIssueTarget] = useState<string | null>(null),
    [priceWarnOff, setPriceWarnOff] = useState(false),
    [profile, setProfile] = useState(snapshot.profile),
    [editing, setEditing] = useState<Holding | null>(null),
    [tradeHolding, setTradeHolding] = useState<Holding>(),
    [addingTrade, setAddingTrade] = useState(false),
    [editingTrade, setEditingTrade] = useState(false),
    [exportOpen, setExportOpen] = useState(false),
    [selectedId, setSelectedId] = useState<string | null>(null),
    [filters, setFilters] = useState(defaultHoldingFilters),
    [working, setBusy] = useState(false),
    [error, setError] = useState(""),
    [ownSection, setOwnSection] = useState<FactsSection>("holdings"),
    cashAttempt = useRef<{ key: string; id: string } | null>(null);
  const section = p.section ?? ownSection,
    setSection = p.onSectionChange ?? setOwnSection,
    currency = snapshot.profile.baseCurrency,
    selectedRaw = snapshot.holdings.find((h) => h.id === selectedId),
    selected = selectedRaw ? withExact(snapshot, selectedRaw) : undefined;
  const removal = useHoldingRemoval({
    snapshot,
    onUpdate,
    flash,
    setWorking: setBusy,
    setError,
    onRemoved: (id) => {
      if (editing?.id === id) setEditing(null);
      if (selectedId === id) setSelectedId(null);
    },
  });
  const busy = working || removal.uncertain;
  const cash = useMemo(
    () => snapshot.holdings.filter((h) => h.assetClass === "现金"),
    [snapshot.holdings],
  );
  const cashGroups = useMemo(() => {
    const amt = (h: Holding) =>
      snapshot.cashBalances?.find((b) => b.holdingId === h.id)?.amount ??
      snapshot.accounting?.holdings[h.id]?.marketValue ??
      String(h.marketValue);
    return [...new Set(cash.map((h) => h.currency))]
      .sort((a, b) =>
        a === currency ? -1 : b === currency ? 1 : a.localeCompare(b),
      )
      .map((code) => {
        const hs = cash
          .filter((h) => h.currency === code)
          .sort(
            (a, b) =>
              Number(amt(b)) - Number(amt(a)) ||
              a.name.localeCompare(b.name, "zh-CN"),
          );
        return {
          currency: code,
          holdings: hs,
          total: sumDecimalStrings(hs.map(amt)),
        };
      });
  }, [cash, currency, snapshot.cashBalances, snapshot.accounting]);
  useEffect(() => {
    if (!issueTarget) return;
    const row = document.getElementById(`asset-${issueTarget}`);
    row?.scrollIntoView?.({ block: "center", behavior: "smooth" });
    row?.focus();
    setIssueTarget(null);
  }, [issueTarget]);
  const openEditor = (h: Holding) => (
    setEditing(withExact(snapshot, h)),
    setError("")
  );
  const locateIssue = (issue: DataIssue) => {
    const id = issue.holdingIds[0];
    const target = snapshot.holdings.find(
      (h) => h.id === (snapshot.optionContracts?.[id]?.underlyingId ?? id),
    );
    if (!target) return;
    setSection(target.assetClass === "现金" ? "savings" : "holdings");
    setFilters({ ...defaultHoldingFilters, showClosed: true });
    setIssueTarget(target.id);
  };
  const repairIssue = (issue: DataIssue) => {
    const h = snapshot.holdings.find((x) => issue.holdingIds.includes(x.id));
    if (!h) return;
    if (issue.code === "missingFxRate")
      setFxCurrency(issue.currency ?? h.currency);
    else if (issue.code === "cashNeedsReconciliation") openEditor(h);
    else setSelectedId(h.id);
  };
  const investments = useMemo(
    () =>
      sortInvestmentHoldings(
        snapshot.holdings.filter(
          (h) => h.assetClass !== "现金" && !snapshot.optionContracts?.[h.id],
        ),
        snapshot,
        filters.sort,
      ),
    [snapshot, filters.sort],
  );
  const displayAccounting = useMemo(
    () =>
      snapshot.accounting
        ? { ...snapshot.accounting, holdings: mergeOptionAccounting(snapshot) }
        : undefined,
    [snapshot],
  );
  const run = async (
    task: () => Promise<void>,
    fail: (e: unknown) => string = String,
  ) => {
    setBusy(true);
    setError("");
    try {
      await task();
    } catch (e) {
      setError(fail(e));
    } finally {
      setBusy(false);
    }
  };
  const cashAttemptId = (key: string) =>
    (cashAttempt.current =
      cashAttempt.current?.key === key
        ? cashAttempt.current
        : { key, id: crypto.randomUUID() }).id;
  const openNewCash = () =>
    openEditor({
      id: "",
      symbol: "",
      name: "",
      assetClass: "现金",
      marketValue: 0,
      costBasis: 0,
      costPrice: null,
      quantity: null,
      currentPrice: null,
      targetPct: 0,
      currency,
      fxRateToBase: null,
      valuationDate: localDateValue(new Date()),
      fxRateSource: "",
      fxRateObservedOn: "",
    });
  const openTrade = (h?: Holding) => (
    setTradeHolding(h ? withExact(snapshot, h) : undefined),
    setAddingTrade(true)
  );
  const refreshPrices = () =>
    run(
      async () => {
        const r = await refreshSecurityPrices();
        onUpdate(r.snapshot);
        if (r.errors.length) setError(r.errors.join("；"));
        else flash(`价格已检查，更新 ${r.updatedCount} 项持仓`);
      },
      (e) => `价格更新失败：${String(e)}`,
    );
  const removeAsset = (h: Holding) =>
    void removal.remove(h, working || editingTrade);
  const errorNotice = error && (
    <Callout tone="danger">
      {error}
      {removal.uncertain && (
        <Act c="secondary" d={working} on={() => void removal.reconcile()}>
          核对删除结果
        </Act>
      )}
    </Callout>
  );
  const renderAssetRow = (item: Holding) => {
    const val = snapshot.holdingValuations?.find(
        (v) => v.holdingId === item.id,
      ),
      isCash = item.assetClass === "现金";
    return (
      <div
        key={item.id}
        id={`asset-${item.id}`}
        tabIndex={-1}
        className="facts-asset-entry"
      >
        <AssetAmountRow
          issues={snapshot.valuationStatus.issues.filter((i) =>
            i.holdingIds.some(
              (id) =>
                id === item.id ||
                snapshot.optionContracts?.[id]?.underlyingId === item.id,
            ),
          )}
          onRepair={repairIssue}
          source={val?.providerName}
          observedOn={val?.observedOn}
          holding={withExact(snapshot, item)}
          exact={displayAccounting?.holdings[item.id]}
          confirmedOn={
            snapshot.cashBalances?.find((b) => b.holdingId === item.id)
              ?.confirmedOn
          }
          onTrade={isCash ? undefined : () => openTrade(item)}
          optionTotals={snapshot.stockOptionTotals?.[item.id]}
          realizedPnl={snapshot.holdingTradeSummaries?.[item.id]?.settledProfit}
          onOpen={() => (isCash ? openEditor(item) : setSelectedId(item.id))}
          disabled={busy}
          canDelete
          onDelete={() => removeAsset(item)}
          onEdit={() => openEditor(item)}
        />
      </div>
    );
  };
  const modalOpen = Boolean(editing || selected || addingTrade);
  const sectionContent = (
    <>
      {!editing && !selected && errorNotice}
      {section === "holdings" &&
        !priceWarnOff &&
        Boolean(snapshot.priceRefreshErrors?.length) && (
          <Callout tone="info" onClose={() => setPriceWarnOff(true)}>
            部分价格更新失败，已保留原值：
            {snapshot.priceRefreshErrors?.join("；")}
          </Callout>
        )}
      {section === "holdings" && (
        <InvestmentOverview
          accounting={displayAccounting}
          baseCurrency={currency}
        />
      )}
      <section
        className={`panel form-panel ${section === "holdings" ? "investment-panel" : "cash-panel"}`}
      >
        {section === "holdings" ? (
          <HoldingsList
            snapshot={snapshot}
            holdings={investments}
            filters={filters}
            onFiltersChange={setFilters}
            renderRow={renderAssetRow}
            onRecordTrade={() => openTrade()}
          />
        ) : !cash.length ? (
          <div
            className="facts-assets"
            role="table"
            aria-label="现金列表"
            aria-colcount={4}
          >
            <div role="row">
              <div role="cell" aria-colspan={4}>
                <EmptyState
                  title="还没有存款账户"
                  action={
                    <Button type="primary" onClick={openNewCash}>
                      添加第一个存款账户
                    </Button>
                  }
                >
                  可按微信、支付宝、各银行卡、公积金等账户分别记录余额。
                </EmptyState>
              </div>
            </div>
          </div>
        ) : (
          <>
            <div
              className="holdings-toolbar cash-toolbar"
              data-presentation="true"
            >
              <div className="position-filters">
                <strong>存款账户</strong>
                <Tag variant="filled">{cash.length} 个</Tag>
              </div>
            </div>
            <div
              className="facts-assets"
              role="table"
              aria-label="现金列表"
              aria-colcount={4}
            >
              <div role="row" className="holdings-list-header cash-list-header">
                {["账户", "余额", "核对日期", "操作"].map((l) => (
                  <span role="columnheader" key={l}>
                    {l}
                  </span>
                ))}
              </div>
              {cashGroups.map((g) => (
                <div
                  role="rowgroup"
                  aria-label={`${g.currency} 存款账户`}
                  key={g.currency}
                >
                  <div
                    role="row"
                    className="holdings-currency-header cash-currency-header"
                  >
                    <div role="cell" aria-colspan={4}>
                      <span className="cash-currency-meta">
                        <strong>{g.currency}</strong>
                        <span>{g.holdings.length} 个账户</span>
                      </span>
                      <Money as="strong" className="num cash-currency-total">
                        {formatAmount(g.total, g.currency)}
                      </Money>
                    </div>
                  </div>
                  {g.holdings.map(renderAssetRow)}
                </div>
              ))}
            </div>
          </>
        )}
      </section>
      {section === "holdings" ? (
        <AllocationChart snapshot={snapshot} />
      ) : (
        <ProfileForm
          profile={profile}
          savedBaseCurrency={snapshot.profile.baseCurrency}
          onChange={setProfile}
          busy={busy}
          run={run}
          onUpdate={onUpdate}
          onSaved={p.onSaved}
          flash={flash}
        />
      )}
    </>
  );
  return (
    <div className="page facts-page">
      <PageHeader
        title="我的情况"
        action={
          <div className="trade-toolbar facts-heading-actions">
            <ExchangeRateAccess snapshot={snapshot} onUpdate={onUpdate} />
            <Button
              icon={<Download size={15} />}
              disabled={busy || modalOpen}
              onClick={() => setExportOpen(true)}
            >
              导出资产
            </Button>
            {section === "holdings" && investments.length > 0 && (
              <Button
                icon={<RefreshCw size={15} />}
                disabled={busy || Boolean(editing)}
                onClick={refreshPrices}
              >
                {busy ? "刷新中…" : "刷新"}
              </Button>
            )}
            <Button
              type="primary"
              icon={<Plus size={16} />}
              disabled={
                busy ||
                Boolean(editing) ||
                (section === "holdings" && addingTrade)
              }
              onClick={section === "holdings" ? () => openTrade() : openNewCash}
            >
              {section === "holdings" ? "记录交易" : "添加存款账户"}
            </Button>
          </div>
        }
      />
      {fxCurrency && (
        <Drawer
          title={`补充 ${fxCurrency} 汇率`}
          onClose={() => setFxCurrency(null)}
        >
          <ExchangeRates
            baseCurrency={currency}
            usedCurrencies={[fxCurrency]}
            onUpdate={onUpdate}
          />
        </Drawer>
      )}
      <AssetOverview
        snapshot={snapshot}
        onLocateIssue={locateIssue}
        issuesDisabled={busy || modalOpen}
      />
      {addingTrade && (
        <Drawer title="记录交易" onClose={() => setAddingTrade(false)}>
          <HoldingTrades
            holding={tradeHolding}
            snapshot={snapshot}
            onUpdate={onUpdate}
            flash={flash}
            onClose={() => setAddingTrade(false)}
          />
        </Drawer>
      )}
      <Tabs
        aria-label="我的情况分类"
        className="facts-tabs"
        activeKey={section}
        onChange={(id) => (setSection(id as FactsSection), setError(""))}
        items={(
          [
            ["holdings", "投资持仓"],
            ["savings", "存款与收支"],
          ] as const
        ).map(([id, label]) => ({
          key: id,
          label: <span className="facts-tab-label">{label}</span>,
          disabled: busy || Boolean(editing) || addingTrade,
          children: section === id ? sectionContent : null,
        }))}
      />
      {(editing || selected) && (
        <Drawer
          title={
            editing
              ? editing.id
                ? "编辑 " + editing.name
                : "添加存款账户"
              : selected!.name
          }
          size={editing ? "default" : "wide"}
          subtitle={
            selected
              ? `${selected.symbol || selected.name} · ${selected.currency} · ${selected.assetClass}`
              : undefined
          }
          resetKey={editing ? "edit" : "detail"}
          busy={busy}
          onClose={() => (setEditing(null), setSelectedId(null), setError(""))}
        >
          {errorNotice}
          {editing ? (
            <AssetEditor
              snapshot={snapshot}
              initial={editing}
              busy={busy}
              run={run}
              cashAttemptId={cashAttemptId}
              onUpdate={onUpdate}
              onSaved={(msg) => (setEditing(null), flash(msg))}
            />
          ) : selected ? (
            <HoldingDetail
              snapshot={snapshot}
              holding={selected}
              busy={busy}
              editingTrade={editingTrade}
              onEditingTradeChange={setEditingTrade}
              onEdit={() => setEditing({ ...selected })}
              onDelete={() => removeAsset(selected)}
              onUpdate={onUpdate}
              flash={flash}
            />
          ) : null}
        </Drawer>
      )}
      {exportOpen && (
        <PortfolioExportDrawer
          snapshot={snapshot}
          flash={flash}
          onClose={() => setExportOpen(false)}
        />
      )}
    </div>
  );
}
