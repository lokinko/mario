import { Plus, RefreshCw } from "lucide-react";
import {
  useCallback,
  useDeferredValue,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import * as WatchApi from "../../api/watch";
import {
  Act,
  Button,
  Callout,
  Drawer,
  Input,
  PageHeader,
  Segmented,
  Sel,
  Tabs,
} from "../../components/ui";
import * as SC from "../../lib/sessionCache";
import { SERVER_DATA_UPDATED } from "../../lib/syncEvents";
import { useRequestGuard } from "../../lib/useRequestGuard";
import { currentSession } from "../../lib/webSession";
import type { Snapshot } from "../../types/user";
import { DividendCalendar } from "./DividendCalendar";
import * as Pres from "./presentation";
import { WatchCatalogEditor } from "./WatchCatalogEditor";
import { WatchCatalogDetails, WatchDetails } from "./WatchDetails";
import { WatchFilters } from "./WatchFilters";
import { WatchList } from "./WatchList";
import { WatchRuleStrip } from "./WatchRuleStrip";
import "./watch.css";

const empty: WatchApi.WatchInput = { symbol: "", name: "", thesis: "" };
const emptyRows: WatchApi.WatchRow[] = [];
const WATCH_CACHE_VERSION = "screen-v1";
const WATCH_BOARD_STALE_MS = 30_000;
const WATCH_CATALOG_STALE_MS = 60_000;

export function BuyWatch({
  snapshot,
  flash,
  onEdited,
  onSaved,
  active = true,
}: {
  snapshot: Snapshot;
  flash: (message: string) => void;
  onEdited: () => void;
  onSaved: () => void;
  active?: boolean;
}) {
  const [mode, setMode] = useState<"watch" | "calendar">("watch");
  const [calendarVisited, setCalendarVisited] = useState(false);
  const [session] = useState(currentSession);
  const [initialBoard] = useState(() =>
    SC.readSessionCacheEntry<WatchApi.WatchBoard>(session, "watch:board", {
      version: WATCH_CACHE_VERSION,
      ttlMs: WATCH_BOARD_STALE_MS,
    }),
  );
  const [initialCatalog] = useState(() =>
    SC.readSessionCacheEntry<WatchApi.CatalogBoard>(session, "watch:catalog", {
      version: WATCH_CACHE_VERSION,
      ttlMs: WATCH_CATALOG_STALE_MS,
    }),
  );
  const [board, setBoardState] = useState(
    initialBoard?.stale ? null : (initialBoard?.value ?? null),
  );
  const [catalog, setCatalogState] = useState(
    initialCatalog?.stale ? null : (initialCatalog?.value ?? null),
  );
  const boardLoadedAtRef = useRef(initialBoard?.updatedAt ?? 0);
  const catalogLoadedAtRef = useRef(initialCatalog?.updatedAt ?? 0);
  const remoteStaleRef = useRef(false);
  const [invalidationTick, setInvalidationTick] = useState(0);
  const setBoard = useCallback(
    (next: WatchApi.WatchBoard) => {
      setBoardState(next);
      boardLoadedAtRef.current = Date.now();
      SC.writeSessionCache(session, "watch:board", next, {
        version: WATCH_CACHE_VERSION,
        persist: "idle",
      });
    },
    [session],
  );
  const setCatalog = useCallback(
    (data: WatchApi.CatalogBoard) => {
      setCatalogState(data);
      catalogLoadedAtRef.current = Date.now();
      SC.writeSessionCache(session, "watch:catalog", data, {
        version: WATCH_CACHE_VERSION,
        persist: "idle",
      });
    },
    [session],
  );
  const [catalogEditing, setCatalogEditing] = useState(false);
  const [catalogError, setCatalogError] = useState("");
  const [group, setGroup] = useState("favorites");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [form, setForm] = useState<WatchApi.WatchInput>(empty);
  const [editing, setEditing] = useState(false);
  const [open, setOpen] = useState(false);
  const [dirty, setDirty] = useState(false);
  const [expanded, setExpanded] = useState<string | null>(null);
  const [criteria, setCriteria] = useState(Pres.defaultCriteria);
  const deferred = useDeferredValue(criteria);
  const [sort, setSort] = useState<Pres.WatchSort>("default");
  const guard = useRequestGuard();
  const catalogGuard = useRequestGuard();

  const loadCatalog = useCallback(
    async (usePrefetch = false) => {
      const current = catalogGuard.begin();
      try {
        const data = await (usePrefetch
          ? SC.consumePrefetch(
              session,
              "watch:catalog",
              WatchApi.getWatchCatalog,
            )
          : WatchApi.getWatchCatalog());
        if (current()) {
          setCatalog(data);
          setCatalogError("");
        }
      } catch (e) {
        if (current()) setCatalogError(String(e));
      }
    },
    [catalogGuard, session, setCatalog],
  );
  const load = useCallback(
    async (usePrefetch = false) => {
      const current = guard.begin();
      try {
        const data = await (usePrefetch
          ? SC.consumePrefetch(session, "watch:board", WatchApi.getWatchBoard)
          : WatchApi.getWatchBoard());
        if (current()) {
          setBoard(data);
          setError("");
        }
      } catch (e) {
        if (current()) setError(String(e));
      }
    },
    [guard, session, setBoard],
  );

  useEffect(() => {
    const onRemoteUpdate = () => {
      SC.invalidateSessionCache(session, (key) => key.startsWith("watch:"));
      remoteStaleRef.current = true;
      setInvalidationTick((value) => value + 1);
    };
    window.addEventListener(SERVER_DATA_UPDATED, onRemoteUpdate);
    return () =>
      window.removeEventListener(SERVER_DATA_UPDATED, onRemoteUpdate);
  }, [session]);

  useEffect(() => {
    if (!active || busy) return;
    const now = Date.now();
    const boardEntry = SC.readSessionCacheEntry<WatchApi.WatchBoard>(
      session,
      "watch:board",
      { version: WATCH_CACHE_VERSION, ttlMs: WATCH_BOARD_STALE_MS },
    );
    const catalogEntry = SC.readSessionCacheEntry<WatchApi.CatalogBoard>(
      session,
      "watch:catalog",
      { version: WATCH_CACHE_VERSION, ttlMs: WATCH_CATALOG_STALE_MS },
    );
    const needBoard =
      remoteStaleRef.current ||
      (boardEntry
        ? boardEntry.stale
        : !boardLoadedAtRef.current ||
          now - boardLoadedAtRef.current >= WATCH_BOARD_STALE_MS);
    const needCatalog =
      remoteStaleRef.current ||
      (catalogEntry
        ? catalogEntry.stale
        : !catalogLoadedAtRef.current ||
          now - catalogLoadedAtRef.current >= WATCH_CATALOG_STALE_MS);
    const prefetch = !remoteStaleRef.current;
    remoteStaleRef.current = false;
    const tasks: Promise<void>[] = [];
    if (needBoard) tasks.push(load(prefetch));
    if (needCatalog) tasks.push(loadCatalog(prefetch));
    if (tasks.length) void Promise.all(tasks);
  }, [active, busy, invalidationTick, load, loadCatalog, session]);

  useEffect(() => {
    if (
      !active ||
      busy ||
      mode !== "watch" ||
      expanded ||
      catalogEditing ||
      open
    )
      return;
    const timer = window.setInterval(() => {
      if (document.visibilityState === "visible") {
        void load();
        void loadCatalog();
      }
    }, 30000);
    return () => window.clearInterval(timer);
  }, [active, expanded, catalogEditing, open, busy, mode, load, loadCatalog]);

  const inspectFromCalendar = useCallback(
    (symbol: string) => {
      const normalized = Pres.canonical(symbol);
      setMode("watch");
      setCriteria({ ...Pres.defaultCriteria, query: normalized });
      const inFavorites = board?.rows.some(
        (row) => Pres.canonical(row.entry.symbol) === normalized,
      );
      if (inFavorites) {
        setGroup("favorites");
        setExpanded(normalized);
        return;
      }
      const catalogMatch = catalog?.rows.find(
        (row) => Pres.canonical(row.company.symbol) === normalized,
      );
      if (catalogMatch) {
        setGroup(catalogMatch.industryId);
        setExpanded(catalogMatch.company.symbol);
        return;
      }
      setExpanded(null);
    },
    [board?.rows, catalog?.rows],
  );

  const activeRules =
    (group === "favorites" ? board?.rules : catalog?.rules) ??
    board?.rules ??
    catalog?.rules;

  const rows = board?.rows ?? emptyRows;
  const own = group === "favorites";
  const favorites = useMemo(
    () => new Set(rows.map((row) => Pres.canonical(row.entry.symbol))),
    [rows],
  );
  const canAdd = Boolean(board) && !error && rows.length < 50;
  const currentRows = useMemo<Pres.WatchDisplayRow[]>(
    () =>
      own
        ? rows.map(Pres.displayWatch)
        : (catalog?.rows.filter(
            (row) => group === "all" || row.industryId === group,
          ) ?? []),
    [own, rows, catalog?.rows, group],
  );
  const publicActive = useMemo(
    () =>
      !own || (expanded && !favorites.has(Pres.canonical(expanded)))
        ? catalog?.rows.find((row) => row.company.symbol === expanded)
        : undefined,
    [own, catalog?.rows, expanded, favorites],
  );
  const holdings = useMemo(
    () =>
      snapshot.holdings.filter((h) =>
        /^(60|68)\d{4}\.(SS|SH)$|^(00|30)\d{4}\.SZ$/i.test(h.symbol),
      ),
    [snapshot.holdings],
  );
  const held = useMemo(
    () =>
      new Set(
        holdings
          .filter(
            (h) =>
              Number(
                snapshot.accounting?.holdings[h.id]?.quantity ??
                  h.quantity ??
                  "0",
              ) > 0,
          )
          .map((h) => Pres.canonical(h.symbol)),
      ),
    [holdings, snapshot.accounting?.holdings],
  );
  const { matches: visible, missing } = useMemo(
    () =>
      Pres.filterFundamentals(
        Pres.selectRows(currentRows, deferred, held, sort),
        deferred.fundamentals,
      ),
    [currentRows, deferred, held, sort],
  );
  const aligned = !!(
    board &&
    catalog &&
    Pres.matchesRules(board.rules, catalog.rules)
  );
  const supplemental = useMemo(() => {
    if (!own || !aligned || !catalog || catalogError || error) return null;
    return Pres.candidates(
      Pres.selectRows(catalog.rows, deferred, held),
      favorites,
      deferred.fundamentals,
    );
  }, [own, aligned, catalog, catalogError, error, deferred, held, favorites]);
  const activeRow = useMemo(
    () => (own ? rows.find((r) => r.entry.symbol === expanded) : undefined),
    [own, rows, expanded],
  );

  const busyRef = useRef(busy);
  busyRef.current = busy;
  const boardRef = useRef(board);
  boardRef.current = board;
  const favoritesRef = useRef(favorites);
  favoritesRef.current = favorites;
  const canAddRef = useRef(canAdd);
  canAddRef.current = canAdd;

  const run = useCallback(
    async (action: () => Promise<WatchApi.WatchBoard | void>) => {
      if (busyRef.current) return false;
      const current = guard.begin();
      busyRef.current = true;
      setBusy(true);
      setError("");
      try {
        const next = await action();
        if (!current()) return false;
        if (next) setBoard(next);
        return true;
      } catch (e) {
        if (current()) setError(String(e));
        return false;
      } finally {
        if (current()) {
          busyRef.current = false;
          setBusy(false);
        }
      }
    },
    [guard, setBoard],
  );

  const refresh = useCallback(() => run(WatchApi.refreshWatch), [run]);
  const add = useCallback(
    (row: Pres.WatchDisplayRow) => {
      if (
        !boardRef.current ||
        favoritesRef.current.has(Pres.canonical(row.company.symbol)) ||
        !canAddRef.current ||
        busyRef.current
      )
        return;
      void run(async () => {
        await WatchApi.saveWatch(
          {
            symbol: row.company.symbol,
            name: row.company.name,
            thesis: "",
          },
          true,
        );
        setExpanded(null);
        flash(
          `已将${row.company.name}加入自选，收盘后自动检查，也可在自选中立即检查。`,
        );
        return WatchApi.getWatchBoard();
      });
    },
    [flash, run],
  );
  const handlePin = useCallback(
    (row: WatchApi.WatchRow) => {
      if (!boardRef.current) return;
      void run(async () => {
        const entry = await WatchApi.setWatchPinned(
          row.entry.symbol,
          !row.entry.pinned,
        );
        const current = boardRef.current;
        if (!current) return;
        return {
          ...current,
          rows: current.rows.map((item) =>
            item.entry.symbol === entry.symbol ? { ...item, entry } : item,
          ),
        };
      });
    },
    [run],
  );
  const handleDetails = useCallback((row: Pres.WatchDisplayRow) => {
    setExpanded(row.company.symbol);
  }, []);
  const handleRetry = useCallback(() => {
    void refresh();
  }, [refresh]);
  const handleRead = useCallback(
    (row: WatchApi.WatchRow) => {
      void run(async () => {
        await WatchApi.readWatchAlerts(row.entry.symbol);
        return WatchApi.getWatchBoard();
      });
    },
    [run],
  );

  const modeSwitcher = (
    <div className="watch-mode-bar" data-presentation="true">
      <Segmented
        aria-label="观察视图"
        value={mode}
        onChange={(next) => {
          const nextMode = next as "watch" | "calendar";
          if (nextMode === "calendar") setCalendarVisited(true);
          setMode(nextMode);
        }}
        options={[
          { value: "watch", label: "买点观察" },
          { value: "calendar", label: "分红日历" },
        ]}
      />
    </div>
  );

  const closeForm = () => {
    setOpen(false);
    setDirty(false);
    onSaved();
  };
  const close = () => {
    if (dirty && !window.confirm("放弃未保存的观察资料？")) return;
    closeForm();
  };
  const edit = (entry?: WatchApi.WatchInput) => {
    setForm(
      entry
        ? { symbol: entry.symbol, name: entry.name, thesis: entry.thesis }
        : empty,
    );
    setEditing(Boolean(entry));
    setDirty(false);
    setOpen(true);
  };
  const change = (key: keyof WatchApi.WatchInput, value: string) => {
    setForm({ ...form, [key]: value });
    setDirty(true);
    onEdited();
  };
  const save = () =>
    void run(async () => {
      await WatchApi.saveWatch(form);
      closeForm();
      flash("已保存观察公司，交易日收盘后自动检查，也可现在检查。");
      return WatchApi.getWatchBoard();
    });
  const reset = () => {
    setCriteria(Pres.defaultCriteria);
    if (!own) setGroup("all");
  };
  const changeGroup = (next: string) => {
    setGroup(next);
    setExpanded(null);
  };
  const list = (items: Pres.WatchDisplayRow[], supplement = false) => {
    if (!activeRules || !items.length) return null;
    return (
      <WatchList
        rows={items}
        supplement={supplement}
        held={held}
        busy={busy}
        rules={activeRules}
        sort={sort}
        onSort={setSort}
        onPin={handlePin}
        favorites={favorites}
        canAdd={canAdd}
        onAdd={add}
        onDetails={handleDetails}
        onRetry={handleRetry}
        onRead={handleRead}
      />
    );
  };

  return (
    <div className="page watch-page">
      <PageHeader
        title="买点观察"
        action={
          <>
            {modeSwitcher}
            {mode === "watch" && activeRules && (
              <div className="watch-primary-actions">
                {catalog?.canEdit && (
                  <Button
                    disabled={busy || open || !!expanded}
                    onClick={() => setCatalogEditing(true)}
                  >
                    维护公共公司
                  </Button>
                )}
                {own && (
                  <Button
                    disabled={busy || !currentRows.length}
                    onClick={() => void refresh()}
                    icon={
                      <RefreshCw
                        size={15}
                        className={busy ? "watch-spinning" : ""}
                      />
                    }
                  >
                    {busy ? "处理中…" : "检查最新收盘"}
                  </Button>
                )}
                <Button
                  type="primary"
                  disabled={busy || !board}
                  onClick={() => edit()}
                  icon={<Plus size={16} />}
                >
                  加入公司
                </Button>
              </div>
            )}
          </>
        }
      />
      <div hidden={mode !== "watch"}>
        {!activeRules ? (
          error || catalogError ? (
            <Callout tone="danger">
              <span>{error || catalogError}</span>
              <Button
                onClick={() => {
                  void load();
                  void loadCatalog();
                }}
              >
                重新读取
              </Button>
            </Callout>
          ) : (
            <p>正在读取观察资料…</p>
          )
        ) : (
          <>
            {catalogEditing && catalog && (
              <WatchCatalogEditor
                board={catalog}
                initialIndustry={
                  own || group === "all"
                    ? catalog.catalog.industries[0].id
                    : group
                }
                onClose={() => {
                  setCatalogEditing(false);
                  onSaved();
                }}
                onEdited={onEdited}
                onSaved={(data) => {
                  catalogGuard.begin();
                  setCatalog(data);
                  setCatalogEditing(false);
                  onSaved();
                  flash("公共公司目录已更新，所有账号可见");
                }}
              />
            )}
            <Tabs
              className="watch-scope"
              aria-label="公司范围"
              activeKey={own ? "favorites" : "all"}
              onChange={changeGroup}
              items={[
                {
                  key: "favorites",
                  label: board ? `我的自选 ${rows.length}` : "我的自选",
                },
                {
                  key: "all",
                  label: catalog
                    ? `全部公司 ${catalog.rows.length}`
                    : "全部公司",
                },
              ]}
            />
            <section className="panel watch-intro">
              <WatchRuleStrip
                rules={activeRules}
                defaults={board?.defaultRules}
                disabled={
                  busy ||
                  !board ||
                  (!own && !aligned) ||
                  open ||
                  !!expanded ||
                  catalogEditing
                }
                onEdited={onEdited}
                onClosed={onSaved}
                onReload={(next) => {
                  guard.invalidate();
                  setError("");
                  setBoard(next);
                  onSaved();
                  void loadCatalog();
                }}
                onSaved={(next) => {
                  guard.invalidate();
                  catalogGuard.invalidate();
                  setError("");
                  setBoard(next);
                  // Never publish a synthetic board with the new rules and old observations.
                  SC.invalidateSessionCache(session, "watch:catalog");
                  setCatalogState(null);
                  onSaved();
                  flash("观察规则已保存，自选与全部公司按新规则计算");
                  void loadCatalog();
                }}
              />
              <details className="watch-method">
                <summary>计算口径与检查时间</summary>
                <p>
                  北京时间 19:00 后检查当日收盘。BOLL(20,2)
                  使用总体标准差，日线与周线分别计算。本周未结束时使用截至观察日的最后收盘。距离
                  =（收盘价 ÷ 所选参考轨价格 −
                  1）×100%，按轨道价格衡量。附近使用上下偏离范围。不高于／不低于先将参考轨乘以（1
                  + 偏移百分比）再比较，均包含边界。
                </p>
                <p>
                  TTM 为过去 365
                  天已实施的税前现金分红，包含特别分红并按送转归一到当前股数。股息率参考价向下取整至分。剩余条件的理论边界最多显示四位小数，排序用未取整的数值。
                </p>
                <p>
                  自选按当前规则比较最近两个有完整数据的收盘日。补充候选先列三项达标的公司，再按收盘价到剩余条件最近边界的涨跌幅绝对值排序。边界按本次分红和轨道静态计算，行情更新后会变化。
                </p>
                <p>
                  基本面筛选只影响当前列表，勾选多项须同时满足。按除息日核对过去五个完整自然年的已实施现金分红，按连续三份年报核对扣非归母净利润与加权平均净资产收益率（ROE）。点击公司查看逐年依据。
                </p>
              </details>
            </section>
            {error && !open && !activeRow && !publicActive && (
              <Callout tone="danger">
                <span>{!board ? `自选读取失败：${error}` : error}</span>
                <Act d={busy} on={() => void load()}>
                  重新读取
                </Act>
              </Callout>
            )}
            {catalogError && !open && !publicActive && (
              <Callout tone="danger">
                <span>公共目录读取失败：{catalogError}</span>
                <Act d={busy} on={() => void loadCatalog()}>
                  重新读取公共目录
                </Act>
              </Callout>
            )}
            {!catalog && !catalogError && (
              <p role="status">正在读取公共目录…</p>
            )}
            {!board && !error && <p role="status">正在读取观察名单…</p>}
            {(own ? board : catalog) && (
              <>
                <WatchFilters
                  criteria={criteria}
                  onChange={setCriteria}
                  group={group}
                  industries={catalog?.catalog.industries ?? []}
                  setGroup={changeGroup}
                  sort={sort}
                  setSort={setSort}
                  reset={reset}
                  missing={missing + (supplemental?.missing ?? 0)}
                  visible={visible.length}
                  total={currentRows.length}
                />
                {own && !rows.length && (
                  <section className="panel watch-empty-start">
                    <h3>暂无观察公司</h3>
                    <div className="watch-empty-actions">
                      <Act c="primary" on={() => edit()}>
                        加入第一家公司
                      </Act>
                      {catalog && (
                        <Act c="text-button" on={() => changeGroup("all")}>
                          浏览全部公司
                        </Act>
                      )}
                    </div>
                  </section>
                )}
                {list(visible)}
                {(!own || currentRows.length > 0) && visible.length === 0 && (
                  <section className="panel watch-no-results">
                    <h3>
                      {own ? "当前筛选下没有自选公司" : "当前筛选下没有公司"}
                    </h3>
                    <Act c="secondary" on={reset}>
                      清除筛选
                    </Act>
                  </section>
                )}
                {own && supplemental && (
                  <section
                    className="watch-supplement"
                    aria-label="其他已满足或接近条件的公司"
                  >
                    <div className="watch-supplement-heading">
                      <h3>其他已满足或接近条件的公司</h3>
                      <Act c="text-button" on={() => changeGroup("all")}>
                        查看全部公司
                      </Act>
                    </div>
                    <p>
                      最多 5 家 ·
                      三项达标优先，其余按距剩余条件的涨跌幅排序。参考价与轨道按本次收盘固定。
                    </p>
                    {supplemental.matches.length ? (
                      list(supplemental.matches, true)
                    ) : (
                      <p className="watch-muted">
                        {catalog?.rows.some((row) => !Pres.dataWarning(row))
                          ? "当前筛选下没有其他满足至少两项的公司。"
                          : "公共目录暂无已核实的最新收盘数据。"}
                      </p>
                    )}
                  </section>
                )}
                {board && catalog && !aligned && !catalogError && (
                  <p role="status">
                    两个列表的规则尚未同步。
                    <Act
                      c="text-button"
                      on={() => {
                        void load();
                        void loadCatalog();
                      }}
                    >
                      同步观察规则
                    </Act>
                  </p>
                )}
                {board && rows.length >= 50 && (
                  <p>自选已达 50 家，请先在自选中移除公司后再添加。</p>
                )}
              </>
            )}
            {publicActive && catalog && !open && (
              <WatchCatalogDetails
                row={publicActive}
                rules={activeRules}
                busy={busy}
                error={error || catalogError}
                joined={favorites.has(publicActive.company.symbol)}
                canAdd={canAdd}
                onClose={() => setExpanded(null)}
                onAdd={() => add(publicActive)}
              />
            )}
            {activeRow && !open && (
              <WatchDetails
                row={activeRow}
                snapshot={snapshot}
                rules={activeRules}
                busy={busy}
                error={error}
                onClose={() => setExpanded(null)}
                onRetry={() => void refresh()}
                onGridEdited={onEdited}
                onGridClosed={onSaved}
                onGridSave={(plan) =>
                  run(() =>
                    WatchApi.saveWatchGrid(activeRow.entry.symbol, plan),
                  )
                }
                onEdit={() => {
                  setExpanded(null);
                  edit(activeRow.entry);
                }}
                onRemove={() => {
                  if (
                    window.confirm(
                      `移除 ${activeRow.entry.name} 的观察资料与观察历史？持仓和交易记录保留。`,
                    )
                  )
                    void run(async () => {
                      await WatchApi.deleteWatch(activeRow.entry.symbol);
                      setExpanded(null);
                      return WatchApi.getWatchBoard();
                    });
                }}
              />
            )}
            {open && (
              <Drawer
                busy={busy}
                dirty={dirty}
                onClose={closeForm}
                title={editing ? "编辑观察公司" : "加入观察公司"}
              >
                <form
                  className="watch-editor"
                  onSubmit={(e) => {
                    e.preventDefault();
                    save();
                  }}
                >
                  {error && <Callout tone="danger">{error}</Callout>}
                  {!editing && holdings.length > 0 && (
                    <label>
                      从已有持仓选择
                      <Sel
                        label="从已有持仓选择"
                        v=""
                        on={(v) => {
                          const h = holdings.find((x) => x.id === v);
                          if (h) {
                            setForm({
                              ...form,
                              symbol: Pres.canonical(h.symbol),
                              name: h.name,
                            });
                            setDirty(true);
                            onEdited();
                          }
                        }}
                        opts={[
                          ["", "手动填写或选择持仓"],
                          ...holdings.map(
                            (h) => [h.id, `${h.name} · ${h.symbol}`] as const,
                          ),
                        ]}
                      />
                    </label>
                  )}
                  <div className="form-grid">
                    <label>
                      证券代码
                      <Input
                        required
                        disabled={editing || busy}
                        value={form.symbol}
                        placeholder="600036.SS"
                        onChange={(e) => change("symbol", e.target.value)}
                      />
                    </label>
                    <label>
                      公司名称
                      <Input
                        required
                        maxLength={80}
                        disabled={busy}
                        value={form.name}
                        onChange={(e) => change("name", e.target.value)}
                      />
                    </label>
                  </div>
                  <label>
                    我认可它的理由
                    <textarea
                      className="ui-input"
                      rows={5}
                      maxLength={2000}
                      disabled={busy}
                      value={form.thesis}
                      placeholder="例如关注的业务、分红依据，以及需要持续核查的事情。可稍后补充。"
                      onChange={(e) => change("thesis", e.target.value)}
                    />
                  </label>
                  <div className="form-actions">
                    <Button disabled={busy} onClick={close}>
                      取消
                    </Button>
                    <Button
                      htmlType="submit"
                      type="primary"
                      disabled={
                        busy || !form.symbol.trim() || !form.name.trim()
                      }
                    >
                      保存观察公司
                    </Button>
                  </div>
                </form>
              </Drawer>
            )}
          </>
        )}
      </div>
      {calendarVisited && (
        <div hidden={mode !== "calendar"}>
          <DividendCalendar
            embedded
            active={active && mode === "calendar"}
            onInspectWatch={inspectFromCalendar}
          />
        </div>
      )}
    </div>
  );
}
