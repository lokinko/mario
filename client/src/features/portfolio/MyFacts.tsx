<<<<<<< HEAD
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
=======
import { Button, Tabs } from "antd";
import { Drawer } from "../../components/Drawer";
import { Money } from "../../components/AmountPrivacy";
import { EmptyState } from "../../components/EmptyState";
import { AssetAmountRow } from "./AssetAmountRow";
import { ExchangeRates } from "./ExchangeRates";
import { ExchangeRateAccess } from "./ExchangeRateAccess";
import { AssetEditor } from "./AssetEditor";
>>>>>>> main
import { AllocationChart } from "./AllocationChart";
import { AssetAmountRow } from "./AssetAmountRow";
import { AssetEditor } from "./AssetEditor";
import { AssetOverview, InvestmentOverview } from "./AssetOverview";
import { ExchangeRateAccess, ExchangeRates } from "./ExchangeRates";
import { HoldingDetail } from "./HoldingDetail";
import { HoldingTrades } from "./HoldingTrades";
<<<<<<< HEAD
import { defaultHoldingFilters, HoldingsList } from "./HoldingsList";
=======
import { HoldingsList, defaultHoldingFilters } from "./HoldingsList";
import { InvestmentOverview } from "./InvestmentOverview";
import { ProfileForm } from "./ProfileForm";
import { sortInvestmentHoldings } from "./holdingMetrics";
import { useHoldingRemoval } from "./useHoldingRemoval";
import { useEffect, useMemo, useRef, useState } from "react";
import { Download, Plus, RefreshCw } from "lucide-react";
import { refreshSecurityPrices } from "../../api/portfolio";
import type { DataIssue, Holding, Snapshot } from "../../types/user";
import { PageHeader } from "../../components/PageHeader";
import { formatAmount } from "../../lib/format";
import { emptyHolding } from "./forms";
>>>>>>> main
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
<<<<<<< HEAD
export type FactsSection = "holdings" | "savings";
export function MyFacts(p: {
=======

const EMPTY_ISSUES: DataIssue[] = [];

export type FactsSection = "holdings" | "savings";

export function MyFacts({
  snapshot,
  onUpdate,
  flash,
  section: requestedSection,
  onSectionChange,
  onSaved,
  active = true,
  dataRevision = 0,
}: {
>>>>>>> main
  section?: FactsSection;
  onSectionChange?: (section: FactsSection) => void;
  onSaved?: () => void;
  snapshot: Snapshot;
  onUpdate: (snapshot: Snapshot) => void;
  flash: (message: string) => void;
  active?: boolean;
  dataRevision?: number;
}) {
<<<<<<< HEAD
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
=======
  const history = useAssetHistory(snapshot, { active, dataRevision });
  const [fxCurrency, setFxCurrency] = useState<string | null>(null);
  const [issueTarget, setIssueTarget] = useState<string | null>(null);
  const [priceWarningDismissed, setPriceWarningDismissed] = useState(false);
  const [profile, setProfile] = useState(snapshot.profile);
  const [editing, setEditing] = useState<Holding | null>(null);
  const [tradeHolding, setTradeHolding] = useState<Holding>();
  const [addingTrade, setAddingTrade] = useState(false);
  const [editingTrade, setEditingTrade] = useState(false);
  const [exportOpen, setExportOpen] = useState(false);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const selectedRaw = snapshot.holdings.find((item) => item.id === selectedId);
  const selected = selectedRaw
    ? withExactValues(snapshot, selectedRaw)
    : undefined;
  const [filters, setFilters] = useState(defaultHoldingFilters);
  const cashAttempt = useRef<{ key: string; id: string } | null>(null);
  const [working, setBusy] = useState(false);
  const [error, setError] = useState("");
>>>>>>> main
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
<<<<<<< HEAD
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
=======
  const [ownSection, setOwnSection] = useState<FactsSection>("holdings");
  const section = requestedSection ?? ownSection;
  const setSection = onSectionChange ?? setOwnSection;
  const currency = snapshot.profile.baseCurrency;
  const cashBalancesMap = useMemo(
    () =>
      new Map(
        (snapshot.cashBalances ?? []).map((balance) => [
          balance.holdingId,
          balance,
        ]),
      ),
    [snapshot.cashBalances],
  );
  const valuationsMap = useMemo(
    () =>
      new Map(
        (snapshot.holdingValuations ?? []).map((valuation) => [
          valuation.holdingId,
          valuation,
        ]),
      ),
    [snapshot.holdingValuations],
  );
  const issuesMap = useMemo(() => {
    const map = new Map<string, DataIssue[]>();
    for (const issue of snapshot.valuationStatus.issues) {
      const targets = new Set<string>();
      for (const id of issue.holdingIds) {
        targets.add(id);
        const underlying = snapshot.optionContracts?.[id]?.underlyingId;
        if (underlying) targets.add(underlying);
      }
      for (const targetId of targets) {
        const list = map.get(targetId);
        if (list) list.push(issue);
        else map.set(targetId, [issue]);
      }
    }
    return map;
  }, [snapshot.valuationStatus.issues, snapshot.optionContracts]);
  const cash = useMemo(
    () => snapshot.holdings.filter((item) => item.assetClass === "现金"),
    [snapshot.holdings],
  );
  const cashGroups = useMemo(() => {
    const cashAmountOf = (item: Holding) =>
      cashBalancesMap.get(item.id)?.amount ??
      snapshot.accounting?.holdings[item.id]?.marketValue ??
      String(item.marketValue);
    return Array.from(new Set(cash.map((item) => item.currency)))
>>>>>>> main
      .sort((a, b) =>
        a === currency ? -1 : b === currency ? 1 : a.localeCompare(b),
      )
      .map((code) => {
<<<<<<< HEAD
        const hs = cash
          .filter((h) => h.currency === code)
          .sort(
            (a, b) =>
              Number(amt(b)) - Number(amt(a)) ||
=======
        const groupHoldings = cash
          .filter((item) => item.currency === code)
          .sort(
            (a, b) =>
              Number(cashAmountOf(b)) - Number(cashAmountOf(a)) ||
>>>>>>> main
              a.name.localeCompare(b.name, "zh-CN"),
          );
        return {
          currency: code,
<<<<<<< HEAD
          holdings: hs,
          total: sumDecimalStrings(hs.map(amt)),
        };
      });
  }, [cash, currency, snapshot.cashBalances, snapshot.accounting]);
=======
          holdings: groupHoldings,
          total: sumDecimalStrings(groupHoldings.map(cashAmountOf)),
        };
      });
  }, [cash, cashBalancesMap, currency, snapshot.accounting?.holdings]);
>>>>>>> main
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
<<<<<<< HEAD
          (h) => h.assetClass !== "现金" && !snapshot.optionContracts?.[h.id],
=======
          (item) =>
            item.assetClass !== "现金" && !snapshot.optionContracts?.[item.id],
>>>>>>> main
        ),
        snapshot,
        filters.sort,
      ),
    [snapshot, filters.sort],
<<<<<<< HEAD
  );
  const displayAccounting = useMemo(
    () =>
      snapshot.accounting
        ? { ...snapshot.accounting, holdings: mergeOptionAccounting(snapshot) }
        : undefined,
    [snapshot],
  );
=======
  );
  const displayAccounting = useMemo(() => {
    if (!snapshot.accounting) return null;
    const provisionalUnderlyings = new Set<string>();
    for (const [child, contract] of Object.entries(
      snapshot.optionContracts ?? {},
    )) {
      const status = snapshot.accounting.holdings[child]?.priceStatus ?? "";
      if (status === "provisional" || status === "unconfirmed") {
        provisionalUnderlyings.add(contract.underlyingId);
      }
    }
    const next = {
      ...snapshot.accounting,
      holdings: { ...snapshot.accounting.holdings },
    };
    for (const [id, totals] of Object.entries(
      snapshot.stockOptionTotals ?? {},
    )) {
      if (next.holdings[id]) {
        next.holdings[id] = {
          ...next.holdings[id],
          priceStatus: provisionalUnderlyings.has(id)
            ? "provisional"
            : next.holdings[id].priceStatus,
          marketValue: totals.marketValue,
          costBasis: totals.costBasis,
          unrealizedProfit: totals.unrealizedProfit,
          settledProfit: totals.settledProfit,
          usable: totals.usable,
        };
      }
    }
    return next;
  }, [
    snapshot.accounting,
    snapshot.optionContracts,
    snapshot.stockOptionTotals,
  ]);

>>>>>>> main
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
<<<<<<< HEAD
    const val = snapshot.holdingValuations?.find(
        (v) => v.holdingId === item.id,
      ),
      isCash = item.assetClass === "现金";
=======
    const tradeSummary = snapshot.holdingTradeSummaries?.[item.id];
    const valuation = valuationsMap.get(item.id);
    const cashBalance = cashBalancesMap.get(item.id);
>>>>>>> main
    return (
      <div
        key={item.id}
        id={`asset-${item.id}`}
        tabIndex={-1}
        className="facts-asset-entry"
      >
        <AssetAmountRow
<<<<<<< HEAD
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
=======
          issues={issuesMap.get(item.id) ?? EMPTY_ISSUES}
          onRepair={repairIssue}
          source={valuation?.providerName}
          observedOn={valuation?.observedOn}
          holding={withExactValues(snapshot, item)}
          exact={displayAccounting?.holdings[item.id]}
          confirmedOn={cashBalance?.confirmedOn}
          onTrade={
            item.assetClass === "现金"
              ? undefined
              : () => {
                  setTradeHolding(withExactValues(snapshot, item));
                  setAddingTrade(true);
                }
          }
>>>>>>> main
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
<<<<<<< HEAD
  const modalOpen = Boolean(editing || selected || addingTrade);
  const sectionContent = (
    <>
      {!editing && !selected && errorNotice}
      {section === "holdings" &&
        !priceWarnOff &&
=======
  const holdingsContent = (
    <>
      {!editing && !selected && section === "holdings" && errorNotice}
      {!priceWarningDismissed &&
>>>>>>> main
        Boolean(snapshot.priceRefreshErrors?.length) && (
          <Callout tone="info" onClose={() => setPriceWarnOff(true)}>
            部分价格更新失败，已保留原值：
            {snapshot.priceRefreshErrors?.join("；")}
          </Callout>
        )}
<<<<<<< HEAD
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
=======
      <InvestmentOverview
        holdings={investments}
        accounting={displayAccounting}
        baseCurrency={currency}
      />
      <section className="panel form-panel investment-panel">
        <HoldingsList
          snapshot={snapshot}
          holdings={investments}
          filters={filters}
          onFiltersChange={setFilters}
          renderRow={renderAssetRow}
          onRecordTrade={() => {
            setTradeHolding(undefined);
            setAddingTrade(true);
          }}
        />
      </section>
      <AllocationChart
        snapshot={snapshot}
        active={active && section === "holdings"}
        dataRevision={dataRevision}
      />
    </>
  );
  const savingsContent = (
    <>
      {!editing && !selected && section === "savings" && errorNotice}
      <section className="panel form-panel cash-panel">
        {cash.length === 0 ? (
>>>>>>> main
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
          <div
            className="facts-assets"
            role="table"
            aria-label="现金列表"
            aria-colcount={4}
          >
            <div role="row" className="holdings-list-header cash-list-header">
              {["账户", "余额", "核对日期", "操作"].map((label) => (
                <span role="columnheader" key={label}>
                  {label}
                </span>
              ))}
            </div>
<<<<<<< HEAD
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
=======
            {cashGroups.map((group) => (
              <div
                role="rowgroup"
                aria-label={`${group.currency} 存款账户`}
                key={group.currency}
              >
                {cashGroups.length > 1 && (
>>>>>>> main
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
<<<<<<< HEAD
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
=======
                )}
                {group.holdings.map(renderAssetRow)}
              </div>
            ))}
          </div>
        )}
      </section>
      <ProfileForm
        profile={profile}
        savedBaseCurrency={snapshot.profile.baseCurrency}
        onChange={setProfile}
        busy={busy}
        run={run}
        onUpdate={onUpdate}
        onSaved={onSaved}
        flash={flash}
      />
>>>>>>> main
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
<<<<<<< HEAD
        issuesDisabled={busy || modalOpen}
=======
        issuesDisabled={
          busy || Boolean(editing) || Boolean(selected) || addingTrade
        }
        history={history}
        active={active}
        dataRevision={dataRevision}
>>>>>>> main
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
<<<<<<< HEAD
        onChange={(id) => (setSection(id as FactsSection), setError(""))}
=======
        onChange={(id) => {
          setSection(id as FactsSection);
          setError("");
        }}
>>>>>>> main
        items={(
          [
            ["holdings", "投资持仓", holdingsContent],
            ["savings", "存款与收支", savingsContent],
          ] as const
        ).map(([id, label, children]) => ({
          key: id,
          label: <span className="facts-tab-label">{label}</span>,
          disabled: busy || Boolean(editing) || addingTrade,
          children,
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
