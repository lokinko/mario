<<<<<<< HEAD
=======
import {
  useCallback,
  useDeferredValue,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { Button, Input, Segmented, Tabs } from "antd";
>>>>>>> main
import { Plus, RefreshCw, Search, SlidersHorizontal } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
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
import { useRequestGuard } from "../../lib/useRequestGuard";
import { currentSession } from "../../lib/webSession";
<<<<<<< HEAD
import type { Snapshot } from "../../types/user";
import { DividendCalendar } from "./DividendCalendar";
import * as Pres from "./presentation";
import "./watch.css";
import { WatchCatalogEditor } from "./WatchCatalogEditor";
import { WatchCatalogDetails, WatchDetails } from "./WatchDetails";
import { WatchList } from "./WatchList";
import { WatchRuleStrip } from "./WatchRuleStrip";
const empty: WatchApi.WatchInput = { symbol: "", name: "", thesis: "" };
function useCached<T>(session: ReturnType<typeof currentSession>, key: string) {
  const [val, setVal] = useState<T | null>(() =>
    SC.readSessionCache<T>(session, key),
  );
  const set = (next: T | ((p: T | null) => T | null)) =>
    setVal((p) => {
      const r =
        typeof next === "function"
          ? (next as (p: T | null) => T | null)(p)
          : next;
      if (r) SC.writeSessionCache(session, key, r);
      return r;
    });
  return [val, set] as const;
}
=======
import {
  fetchSessionCache,
  invalidateSessionCache,
  readSessionCacheEntry,
  writeSessionCache,
} from "../../lib/sessionCache";
import { SERVER_DATA_UPDATED } from "../../lib/syncEvents";
import "./watch.css";

import { WatchRuleStrip } from "./WatchRuleStrip";
import { rulesSummary } from "./rules";
import { WatchCatalogEditor } from "./WatchCatalogEditor";
import { WatchList } from "./WatchList";
import { WatchCatalogDetails } from "./WatchCatalogDetails";
import { WatchDetails } from "./WatchDetails";
import { DividendCalendar } from "./DividendCalendar";
import {
  canonical,
  displayWatch,
  type WatchDisplayRow,
  statuses,
  selectRows,
  sortOptions,
  type WatchSort,
} from "./presentation";

const empty: WatchInput = { symbol: "", name: "", thesis: "" };
const emptyRows: WatchRow[] = [];
const WATCH_BOARD_STALE_MS = 30_000;
const WATCH_CATALOG_STALE_MS = 60_000;

>>>>>>> main
export function BuyWatch({
  snapshot,
  onAsk,
  flash,
  onEdited,
  onSaved,
<<<<<<< HEAD
  active: isViewActive = true,
=======
  active = true,
>>>>>>> main
}: {
  snapshot: Snapshot;
  onAsk: (question: string) => void;
  flash: (message: string) => void;
  onEdited: () => void;
  onSaved: () => void;
  active?: boolean;
}) {
<<<<<<< HEAD
  const [mode, setMode] = useState<"watch" | "calendar">("watch"),
    [session] = useState(currentSession),
    [board, setBoard] = useCached<WatchApi.WatchBoard>(session, "watch:board"),
    [catalog, setCatalog] = useCached<WatchApi.CatalogBoard>(
      session,
      "watch:catalog",
    ),
    [catalogEditing, setCatalogEditing] = useState(false),
    [catalogError, setCatalogError] = useState(""),
    [group, setGroup] = useState("favorites"),
    [error, setError] = useState(""),
    [busy, setBusy] = useState(false),
    [form, setForm] = useState<WatchApi.WatchInput>(empty),
    [editing, setEditing] = useState(false),
    [open, setOpen] = useState(false),
    [dirty, setDirty] = useState(false),
    [expanded, setExpanded] = useState<string | null>(null),
    [query, setQuery] = useState(""),
    [sort, setSort] = useState<Pres.WatchSort>("yield"),
    [ownership, setOwnership] = useState("all"),
    guard = useRequestGuard(),
    catalogGuard = useRequestGuard();
  const loadOne = async <T,>(
    g: typeof guard,
    key: string,
    fetcher: () => Promise<T>,
    setData: (d: T) => void,
    setErr: (e: string) => void,
    usePrefetch = false,
  ) => {
    const cur = g.begin();
    try {
      const data = await (usePrefetch
        ? SC.consumePrefetch(session, key, fetcher)
        : fetcher());
      if (cur()) (setData(data), setErr(""));
    } catch (e) {
      if (cur()) setErr(String(e));
    }
  };
  const loadCatalog = (p = false) =>
    loadOne(
      catalogGuard,
      "watch:catalog",
      WatchApi.getWatchCatalog,
      setCatalog,
      setCatalogError,
      p,
    );
  const load = (p = false) =>
    loadOne(
      guard,
      "watch:board",
      WatchApi.getWatchBoard,
      setBoard,
      setError,
      p,
    );
  useEffect(() => {
    void Promise.all([load(true), loadCatalog(true)]);
  }, []);
  useEffect(() => {
    if (!isViewActive || busy || mode !== "watch") return;
    const t = window.setInterval(() => {
      if (document.visibilityState === "visible")
        void (group === "favorites" ? load() : loadCatalog());
    }, 30000);
    return () => window.clearInterval(t);
  }, [isViewActive, group, busy, mode]);
  const inspectFromCalendar = (symbol: string) => {
    const norm = Pres.canonical(symbol);
    setMode("watch");
    setQuery(norm);
    if (board?.rows.some((r) => Pres.canonical(r.entry.symbol) === norm)) {
      setGroup("favorites");
      setExpanded(norm);
    } else {
      const m = catalog?.rows.find(
        (r) => Pres.canonical(r.company.symbol) === norm,
      );
      if (m) (setGroup(m.industryId), setExpanded(m.company.symbol));
    }
  };
  const rules =
    (group === "favorites" ? board?.rules : catalog?.rules) ??
    board?.rules ??
    catalog?.rules;
=======
  const [mode, setMode] = useState<"watch" | "calendar">("watch");
  const [calendarVisited, setCalendarVisited] = useState(false);
  const [session] = useState(currentSession);
  const [board, setBoardState] = useState<WatchBoard | null>(
    () =>
      readSessionCacheEntry<WatchBoard>(session, "watch:board", {
        ttlMs: WATCH_BOARD_STALE_MS,
      })?.value ?? null,
  );
  const [catalog, setCatalogState] = useState<CatalogBoard | null>(
    () =>
      readSessionCacheEntry<CatalogBoard>(session, "watch:catalog", {
        ttlMs: WATCH_CATALOG_STALE_MS,
      })?.value ?? null,
  );
  const boardLoadedAtRef = useRef<number>(
    readSessionCacheEntry<WatchBoard>(session, "watch:board", {
      ttlMs: WATCH_BOARD_STALE_MS,
    })?.updatedAt ?? 0,
  );
  const catalogLoadedAtRef = useRef<number>(
    readSessionCacheEntry<CatalogBoard>(session, "watch:catalog", {
      ttlMs: WATCH_CATALOG_STALE_MS,
    })?.updatedAt ?? 0,
  );
  const remoteStaleRef = useRef(false);
  const [invalidationTick, setInvalidationTick] = useState(0);
  const setBoard = useCallback(
    (next: WatchBoard) => {
      setBoardState(next);
      boardLoadedAtRef.current = Date.now();
      writeSessionCache(session, "watch:board", next, { persist: "idle" });
    },
    [session],
  );
  const setCatalog = useCallback(
    (
      next:
        CatalogBoard | ((previous: CatalogBoard | null) => CatalogBoard | null),
    ) => {
      setCatalogState((previous) => {
        const resolved = typeof next === "function" ? next(previous) : next;
        if (resolved) {
          catalogLoadedAtRef.current = Date.now();
          writeSessionCache(session, "watch:catalog", resolved, {
            persist: "idle",
          });
        }
        return resolved;
      });
    },
    [session],
  );
  const [catalogEditing, setCatalogEditing] = useState(false);
  const [catalogError, setCatalogError] = useState("");
  const [group, setGroup] = useState("favorites");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [form, setForm] = useState<WatchInput>(empty);
  const [editing, setEditing] = useState(false);
  const [open, setOpen] = useState(false);
  const [dirty, setDirty] = useState(false);
  const [expanded, setExpanded] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const deferredQuery = useDeferredValue(query);
  const [sort, setSort] = useState<WatchSort>("yield");
  const [ownership, setOwnership] = useState("all");
  const guard = useRequestGuard();
  const catalogGuard = useRequestGuard();
  const loadCatalog = useCallback(
    async (usePrefetch = false) => {
      const current = catalogGuard.begin();
      try {
        const data = await fetchSessionCache(
          session,
          "watch:catalog",
          getWatchCatalog,
          { persist: "idle", usePrefetch },
        );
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
        const data = await fetchSessionCache(
          session,
          "watch:board",
          getWatchBoard,
          { persist: "idle", usePrefetch },
        );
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
      invalidateSessionCache(session, (key) => key.startsWith("watch:"));
      remoteStaleRef.current = true;
      setInvalidationTick((value) => value + 1);
    };
    window.addEventListener(SERVER_DATA_UPDATED, onRemoteUpdate);
    return () =>
      window.removeEventListener(SERVER_DATA_UPDATED, onRemoteUpdate);
  }, [session]);
  useEffect(() => {
    if (!active) return;
    const now = Date.now();
    const boardEntry = readSessionCacheEntry<WatchBoard>(
      session,
      "watch:board",
      { ttlMs: WATCH_BOARD_STALE_MS },
    );
    const catalogEntry = readSessionCacheEntry<CatalogBoard>(
      session,
      "watch:catalog",
      { ttlMs: WATCH_CATALOG_STALE_MS },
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
    remoteStaleRef.current = false;
    // Load personal rows and the compact directory concurrently, reusing any bootstrap prefetch.
    const tasks: Promise<void>[] = [];
    if (needBoard) tasks.push(load(true));
    if (needCatalog) tasks.push(loadCatalog(true));
    if (tasks.length) void Promise.all(tasks);
  }, [active, invalidationTick, load, loadCatalog, session]);
  useEffect(() => {
    if (!active || busy || mode !== "watch") return;
    const timer = window.setInterval(() => {
      if (document.visibilityState === "visible") {
        if (group === "favorites") void load();
        else void loadCatalog();
      }
    }, 30000);
    return () => window.clearInterval(timer);
  }, [active, group, busy, mode, load, loadCatalog]);

  const inspectFromCalendar = useCallback(
    (symbol: string) => {
      const normalized = canonical(symbol);
      setMode("watch");
      const inFavorites = board?.rows.some(
        (row) => canonical(row.entry.symbol) === normalized,
      );
      if (inFavorites) {
        setGroup("favorites");
        setQuery(normalized);
        setExpanded(normalized);
        return;
      }
      const catalogMatch = catalog?.rows.find(
        (row) => canonical(row.company.symbol) === normalized,
      );
      if (catalogMatch) {
        setGroup(catalogMatch.industryId);
        setQuery(normalized);
        setExpanded(catalogMatch.company.symbol);
        return;
      }
      setQuery(normalized);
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
    () => new Set(rows.map((row) => row.entry.symbol)),
    [rows],
  );
  const canAdd = Boolean(board) && rows.length < 50;
  const currentRows = useMemo<WatchDisplayRow[]>(
    () =>
      own
        ? rows.map(displayWatch)
        : (catalog?.rows.filter((row) => row.industryId === group) ?? []),
    [own, rows, catalog?.rows, group],
  );
  const publicActive = useMemo(
    () =>
      !own
        ? catalog?.rows.find((row) => row.company.symbol === expanded)
        : undefined,
    [own, catalog?.rows, expanded],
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
          .map((h) => canonical(h.symbol)),
      ),
    [holdings, snapshot.accounting?.holdings],
  );
  const visible = useMemo(
    () => selectRows(currentRows, deferredQuery, sort, held, ownership),
    [currentRows, deferredQuery, sort, held, ownership],
  );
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
    async (action: () => Promise<WatchBoard | void>) => {
      if (busyRef.current) return false;
      const current = guard.begin();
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
        if (current()) setBusy(false);
      }
    },
    [guard, setBoard],
  );

  const refresh = useCallback(() => run(refreshWatch), [run]);
  const add = useCallback(
    (row: WatchDisplayRow) => {
      if (
        !boardRef.current ||
        favoritesRef.current.has(row.company.symbol) ||
        !canAddRef.current ||
        busyRef.current
      )
        return;
      void run(async () => {
        await saveWatch(
          {
            symbol: row.company.symbol,
            name: row.company.name,
            thesis: "",
          },
          true,
        );
        flash(
          `已将${row.company.name}加入自选，收盘后自动检查，也可在自选中立即检查。`,
        );
        return getWatchBoard();
      });
    },
    [flash, run],
  );
  const handlePin = useCallback(
    (row: WatchRow) => {
      if (!boardRef.current) return;
      void run(async () => {
        const entry = await setWatchPinned(row.entry.symbol, !row.entry.pinned);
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
  const handleDetails = useCallback((row: WatchDisplayRow) => {
    setExpanded(row.company.symbol);
  }, []);
  const handleRetry = useCallback(() => {
    void refresh();
  }, [refresh]);
  const handleRead = useCallback(
    (row: WatchRow) => {
      void run(async () => {
        await readWatchAlerts(row.entry.symbol);
        return getWatchBoard();
      });
    },
    [run],
  );

>>>>>>> main
  const modeSwitcher = (
    <div className="watch-mode-bar" data-presentation="true">
      <Segmented
        aria-label="观察视图"
        value={mode}
<<<<<<< HEAD
        onChange={(v) => setMode(v as "watch" | "calendar")}
=======
        onChange={(next) => {
          const nextMode = next as "watch" | "calendar";
          if (nextMode === "calendar") setCalendarVisited(true);
          setMode(nextMode);
        }}
>>>>>>> main
        options={[
          { value: "watch", label: "买点观察" },
          { value: "calendar", label: "分红日历" },
        ]}
      />
    </div>
  );
<<<<<<< HEAD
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
    [holdings, snapshot.accounting],
  );
  if (mode === "calendar")
    return (
      <div className="page watch-page">
        <PageHeader title="买点观察" action={modeSwitcher} />
        <DividendCalendar
          embedded
          active={isViewActive}
          onAsk={onAsk}
          onInspectWatch={inspectFromCalendar}
        />
      </div>
    );
  if (!rules)
    return (
      <div className="page watch-page">
        <PageHeader title="买点观察" action={modeSwitcher} />
        {error || catalogError ? (
          <Callout tone="danger">
            <span>{error || catalogError}</span>
            <Button onClick={() => (void load(), void loadCatalog())}>
              重新读取
            </Button>
          </Callout>
        ) : (
          <p>正在读取观察资料…</p>
        )}
      </div>
    );
  const run = async (action: () => Promise<WatchApi.WatchBoard | void>) => {
    if (busy) return false;
    const cur = guard.begin();
    setBusy(true);
    setError("");
    try {
      const next = await action();
      if (!cur()) return false;
      if (next) setBoard(next);
      return true;
    } catch (e) {
      if (cur()) setError(String(e));
      return false;
    } finally {
      if (cur()) setBusy(false);
    }
  };
  const closeForm = () => (setOpen(false), setDirty(false), onSaved());
  const edit = (entry?: WatchApi.WatchInput) => {
=======

  const close = () => {
    if (dirty && !window.confirm("放弃未保存的观察资料？")) return;
    setOpen(false);
    setDirty(false);
    onSaved();
  };
  const edit = (entry?: WatchInput) => {
>>>>>>> main
    setForm(
      entry
        ? { symbol: entry.symbol, name: entry.name, thesis: entry.thesis }
        : empty,
    );
    setEditing(Boolean(entry));
    setDirty(false);
    setOpen(true);
  };
<<<<<<< HEAD
  const change = (key: keyof WatchApi.WatchInput, value: string) => (
    setForm({ ...form, [key]: value }),
    setDirty(true),
    onEdited()
  );
  const rows = board?.rows ?? [],
    own = group === "favorites",
    favorites = new Set(rows.map((r) => r.entry.symbol)),
    canAdd = Boolean(board) && rows.length < 50,
    currentRows: Pres.WatchDisplayRow[] = own
      ? rows.map(Pres.displayWatch)
      : (catalog?.rows.filter((r) => r.industryId === group) ?? []),
    publicActive = !own
      ? catalog?.rows.find((r) => r.company.symbol === expanded)
      : undefined,
    activeRow = own ? rows.find((r) => r.entry.symbol === expanded) : undefined,
    visible = Pres.selectRows(currentRows, query, sort, held, ownership),
    refresh = () => run(WatchApi.refreshWatch);
  const add = (row: Pres.WatchDisplayRow) => {
    if (!board || favorites.has(row.company.symbol) || !canAdd || busy) return;
    void run(async () => {
      await WatchApi.saveWatch(
        { symbol: row.company.symbol, name: row.company.name, thesis: "" },
        true,
      );
      flash(
        `已将${row.company.name}加入自选，收盘后自动检查，也可在自选中立即检查。`,
      );
      return WatchApi.getWatchBoard();
    });
  };
  const reset = () => (setQuery(""), setOwnership("all"));
  const changeGroup = (next: string) => (
    setGroup(next),
    setExpanded(null),
    board && setError(""),
    reset()
  );
=======
  const change = (key: keyof WatchInput, value: string) => {
    setForm({ ...form, [key]: value });
    setDirty(true);
    onEdited();
  };
  const save = () =>
    void run(async () => {
      await saveWatch(form);
      setOpen(false);
      setDirty(false);
      onSaved();
      flash("已保存观察公司，交易日收盘后自动检查，也可现在检查。");
      return getWatchBoard();
    });
  const ask = (row: WatchRow) => {
    if (!activeRules) return;
    const { entry, latest } = row;
    onAsk(
      `请讨论买点观察名单中的${entry.name}（${entry.symbol}）。我的关注理由：${entry.thesis || "尚未补充，请帮助核查"}。观察规则是${rulesSummary(activeRules)}。${latest ? `最近观察日期是${latest.observedOn}，状态为${statuses[latest.status]}。` : "尚无行情观察结果。"}请结合授权的当前持仓、现金和最近真实交易，讨论现在是否值得进一步研究买入或加仓；核查分红持续性和公司经营的支持与反方证据，区分已知事实和待核查项。不要仅由BOLL位置断言低估，也不要给出未经约定的精确买入数量。`,
    );
  };
  const reset = () => {
    setQuery("");
    setOwnership("all");
  };
  const changeGroup = (next: string) => {
    setGroup(next);
    setExpanded(null);
    if (board) setError("");
    reset();
  };

>>>>>>> main
  return (
    <div className="page watch-page">
      <PageHeader
        title="买点观察"
        action={
          <>
            {modeSwitcher}
            {mode === "watch" && activeRules && (
              <>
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
              </>
            )}
          </>
        }
      />
<<<<<<< HEAD
      {catalogEditing && catalog && (
        <WatchCatalogEditor
          board={catalog}
          initialIndustry={own ? catalog.catalog.industries[0].id : group}
          onClose={() => (setCatalogEditing(false), onSaved())}
          onEdited={onEdited}
          onSaved={(data) => (
            catalogGuard.begin(),
            setCatalog(data),
            setCatalogEditing(false),
            onSaved(),
            flash("公共公司目录已更新，所有账号可见")
          )}
        />
      )}
      <Tabs
        className="watch-industry-tabs"
        aria-label="公司分组"
        activeKey={group}
        onChange={changeGroup}
        items={[
          { key: "favorites", label: board ? `自选 ${rows.length}` : "自选" },
          ...(catalog?.catalog.industries.map((ind) => ({
            key: ind.id,
            label: `${ind.name} ${ind.companies.length}`,
          })) ?? []),
        ]}
      />
      <section className="panel watch-intro">
        <WatchRuleStrip
          rules={board?.rules ?? rules}
          defaults={board?.defaultRules}
          disabled={busy || !board || open || !!expanded || catalogEditing}
          onEdited={onEdited}
          onClosed={onSaved}
          onReload={(next) => (
            guard.invalidate(),
            setBoard(next),
            onSaved(),
            void loadCatalog()
          )}
          onSaved={(next) => {
            guard.invalidate();
            catalogGuard.invalidate();
            setBoard(next);
            setCatalog((prev) =>
              prev
                ? {
                    ...prev,
                    rules: next.rules,
                    rows: prev.rows.map((r) => ({
                      ...r,
                      latest: null,
                      dividendPrices: [],
                    })),
                  }
                : prev,
            );
            onSaved();
            flash("观察规则已保存，自选与行业列表按新规则计算");
            void loadCatalog();
          }}
        />
        <details className="watch-method">
          <summary>计算口径与检查时间</summary>
          <p>
            北京时间 19:00 后检查当日收盘。BOLL(20,2)
            使用总体标准差，日线与周线分别计算；本周未结束时使用截至观察日的最后收盘。距离
            =（收盘价 ÷ 所选参考轨价格 −
            1）×100%，按轨道价格衡量。附近使用上下偏离范围；不高于／不低于先将参考轨乘以（1
            + 偏移百分比）再比较，均包含边界。
          </p>
          <p>
            TTM 为过去 365
            天已实施的税前现金分红，包含特别分红并按送转归一到当前股数；参考价只对应股息率条件。基本面与分红持续性在讨论中核查。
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
          <span>行业目录读取失败：{catalogError}</span>
          <Act d={busy} on={() => void loadCatalog()}>
            重新读取行业目录
          </Act>
        </Callout>
      )}
      {!catalog && !catalogError && <p role="status">正在读取行业目录…</p>}
      {!board && !error && <p role="status">正在读取观察名单…</p>}
      {(own ? board : catalog) && (
        <>
          {currentRows.length > 0 && (
            <>
              <div className="watch-toolbar" data-presentation>
                <div className="watch-search">
                  <Input
                    prefix={<Search size={16} />}
                    aria-label="搜索观察公司"
                    placeholder={
                      own ? "搜索名称、代码或关注理由" : "搜索名称或代码"
                    }
                    value={query}
                    onChange={(e) => setQuery(e.target.value)}
                  />
                </div>
                <label className="watch-select">
                  <SlidersHorizontal size={15} />
                  <Sel
                    label="持仓筛选"
                    v={ownership}
                    on={setOwnership}
                    opts={[
                      ["all", "全部持仓状态"],
                      ["held", "已持有"],
                      ["unheld", "未持有"],
                    ]}
                  />
                </label>
                <label className="watch-sort">
                  排序
                  <Sel
                    label="观察排序"
                    v={sort}
                    on={(v) => setSort(v as Pres.WatchSort)}
                    opts={Object.entries(Pres.sortOptions)}
                  />
                </label>
              </div>
              <div className="watch-result-meta">
                <span className="sr-only" aria-live="polite">
                  显示 {visible.length} / {currentRows.length} 家
                </span>
                {(query || ownership !== "all") && (
                  <Act c="text-button" on={reset}>
                    清除筛选
                  </Act>
                )}
              </div>
            </>
          )}
          {own && !rows.length && (
            <section className="panel watch-empty-start">
              <h3>暂无观察公司</h3>
              <div className="watch-empty-actions">
                <Act c="primary" on={() => edit()}>
                  加入第一家公司
                </Act>
                {catalog && (
                  <Act
                    c="text-button"
                    on={() => changeGroup(catalog.catalog.industries[0].id)}
                  >
                    按行业浏览公司
                  </Act>
                )}
              </div>
            </section>
          )}
          {visible.length > 0 && (
            <WatchList
              rows={visible}
              held={held}
              busy={busy}
              rules={rules}
              sort={sort}
              onSort={setSort}
              favorites={favorites}
              canAdd={canAdd}
              onAdd={add}
              onDetails={(r) => setExpanded(r.company.symbol)}
              onRetry={() => void refresh()}
              onPin={(r) =>
                board &&
                void run(async () => {
                  const entry = await WatchApi.setWatchPinned(
                    r.entry.symbol,
                    !r.entry.pinned,
                  );
                  return {
                    ...board,
                    rows: board.rows.map((x) =>
                      x.entry.symbol === entry.symbol ? { ...x, entry } : x,
                    ),
                  };
                })
              }
              onRead={(r) =>
                void run(
                  async () => (
                    await WatchApi.readWatchAlerts(r.entry.symbol),
                    WatchApi.getWatchBoard()
                  ),
                )
              }
            />
          )}
          {currentRows.length > 0 && visible.length === 0 && (
            <section className="panel watch-no-results">
              <h3>当前条件下没有公司</h3>
              <Act c="secondary" on={reset}>
                清除筛选
              </Act>
            </section>
          )}
          {!own && board && !canAdd && (
            <p>自选已达 50 家，请先在自选中移除公司后再添加。</p>
          )}
        </>
      )}
      {publicActive && catalog && !open && (
        <WatchCatalogDetails
          row={publicActive}
          rules={rules}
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
          rules={rules}
          busy={busy}
          error={error}
          onClose={() => setExpanded(null)}
          onRetry={() => void refresh()}
          onGridEdited={onEdited}
          onGridClosed={onSaved}
          onGridSave={(plan) =>
            run(() => WatchApi.saveWatchGrid(activeRow.entry.symbol, plan))
          }
          onAsk={() => {
            setExpanded(null);
            const { entry, latest } = activeRow;
            onAsk(
              `请讨论买点观察名单中的${entry.name}（${entry.symbol}）。我的关注理由：${entry.thesis || "尚未补充，请帮助核查"}。观察规则是${Pres.rulesSummary(rules)}。${latest ? `最近观察日期是${latest.observedOn}，状态为${Pres.statuses[latest.status]}。` : "尚无行情观察结果。"}请结合授权的当前持仓、现金和最近真实交易，讨论现在是否值得进一步研究买入或加仓；核查分红持续性和公司经营的支持与反方证据，区分已知事实和待核查项。不要仅由BOLL位置断言低估，也不要给出未经约定的精确买入数量。`,
            );
          }}
          onEdit={() => (setExpanded(null), edit(activeRow.entry))}
          onRemove={() =>
            window.confirm(
              `移除 ${activeRow.entry.name} 的观察资料与观察历史？持仓和交易记录保留。`,
            ) &&
            void run(
              async () => (
                await WatchApi.deleteWatch(activeRow.entry.symbol),
                setExpanded(null),
                WatchApi.getWatchBoard()
              ),
            )
          }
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
              void run(async () => {
                await WatchApi.saveWatch(form);
                closeForm();
                flash("已保存观察公司，交易日收盘后自动检查，也可现在检查。");
                return WatchApi.getWatchBoard();
              });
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
                    if (h)
                      (setForm({
                        ...form,
                        symbol: Pres.canonical(h.symbol),
                        name: h.name,
                      }),
                        setDirty(true),
                        onEdited());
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
              <Button
                disabled={busy}
                onClick={() =>
                  (!dirty || window.confirm("放弃未保存的观察资料？")) &&
                  closeForm()
                }
              >
                取消
              </Button>
              <Button
                htmlType="submit"
                type="primary"
                disabled={busy || !form.symbol.trim() || !form.name.trim()}
              >
                保存观察公司
              </Button>
            </div>
          </form>
        </Drawer>
=======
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
                  group === "favorites"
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
              className="watch-industry-tabs"
              aria-label="公司分组"
              activeKey={group}
              onChange={changeGroup}
              items={[
                {
                  key: "favorites",
                  label: board ? `自选 ${rows.length}` : "自选",
                },
                ...(catalog?.catalog.industries.map((industry) => ({
                  key: industry.id,
                  label: `${industry.name} ${industry.companies.length}`,
                })) ?? []),
              ]}
            />
            <section className="panel watch-intro">
              <WatchRuleStrip
                rules={board?.rules ?? activeRules}
                defaults={board?.defaultRules}
                disabled={
                  busy || !board || open || !!expanded || catalogEditing
                }
                onEdited={onEdited}
                onClosed={onSaved}
                onReload={(next) => {
                  guard.invalidate();
                  setBoard(next);
                  onSaved();
                  void loadCatalog();
                }}
                onSaved={(next) => {
                  guard.invalidate();
                  catalogGuard.invalidate();
                  setBoard(next);
                  setCatalog((previous) =>
                    previous
                      ? {
                          ...previous,
                          rules: next.rules,
                          rows: previous.rows.map((row) => ({
                            ...row,
                            latest: null,
                            dividendPrices: [],
                          })),
                        }
                      : previous,
                  );
                  onSaved();
                  flash("观察规则已保存，自选与行业列表按新规则计算");
                  void loadCatalog();
                }}
              />
              <details className="watch-method">
                <summary>计算口径与检查时间</summary>
                <p>
                  北京时间 19:00 后检查当日收盘。BOLL(20,2)
                  使用总体标准差，日线与周线分别计算；本周未结束时使用截至观察日的最后收盘。距离
                  =（收盘价 ÷ 所选参考轨价格 −
                  1）×100%，按轨道价格衡量。附近使用上下偏离范围；不高于／不低于先将参考轨乘以（1
                  + 偏移百分比）再比较，均包含边界。
                </p>
                <p>
                  TTM 为过去 365
                  天已实施的税前现金分红，包含特别分红并按送转归一到当前股数；参考价只对应股息率条件。基本面与分红持续性在讨论中核查。
                </p>
              </details>
            </section>
            {error && !open && !activeRow && !publicActive && (
              <Callout tone="danger">
                <span>{!board ? `自选读取失败：${error}` : error}</span>
                <button disabled={busy} onClick={() => void load()}>
                  重新读取
                </button>
              </Callout>
            )}
            {catalogError && !open && !publicActive && (
              <Callout tone="danger">
                <span>行业目录读取失败：{catalogError}</span>
                <button disabled={busy} onClick={() => void loadCatalog()}>
                  重新读取行业目录
                </button>
              </Callout>
            )}
            {!catalog && !catalogError && (
              <p role="status">正在读取行业目录…</p>
            )}
            {!board && !error && <p role="status">正在读取观察名单…</p>}
            {(own ? board : catalog) && (
              <>
                {currentRows.length > 0 && (
                  <div className="watch-toolbar" data-presentation>
                    <div className="watch-search">
                      <Input
                        prefix={<Search size={16} />}
                        aria-label="搜索观察公司"
                        placeholder={
                          own ? "搜索名称、代码或关注理由" : "搜索名称或代码"
                        }
                        value={query}
                        onChange={(e) => setQuery(e.target.value)}
                      />
                    </div>
                    <label className="watch-select">
                      <SlidersHorizontal size={15} />
                      <select
                        aria-label="持仓筛选"
                        value={ownership}
                        onChange={(e) => setOwnership(e.target.value)}
                      >
                        <option value="all">全部持仓状态</option>
                        <option value="held">已持有</option>
                        <option value="unheld">未持有</option>
                      </select>
                    </label>
                    <label className="watch-sort">
                      排序
                      <select
                        aria-label="观察排序"
                        value={sort}
                        onChange={(e) => setSort(e.target.value as WatchSort)}
                      >
                        {Object.entries(sortOptions).map(([value, label]) => (
                          <option key={value} value={value}>
                            {label}
                          </option>
                        ))}
                      </select>
                    </label>
                    <span className="sr-only" aria-live="polite">
                      显示 {visible.length} / {currentRows.length} 家
                    </span>
                    {(query || ownership !== "all") && (
                      <button
                        type="button"
                        className="text-button watch-clear-filter"
                        onClick={reset}
                      >
                        清除筛选
                      </button>
                    )}
                  </div>
                )}
                {own && !rows.length && (
                  <section className="panel watch-empty-start">
                    <h3>暂无观察公司</h3>
                    <div className="watch-empty-actions">
                      <button className="primary" onClick={() => edit()}>
                        加入第一家公司
                      </button>
                      {catalog && (
                        <button
                          className="text-button"
                          onClick={() =>
                            changeGroup(catalog.catalog.industries[0].id)
                          }
                        >
                          按行业浏览公司
                        </button>
                      )}
                    </div>
                  </section>
                )}
                {visible.length > 0 && (
                  <WatchList
                    rows={visible}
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
                )}
                {currentRows.length > 0 && visible.length === 0 && (
                  <section className="panel watch-no-results">
                    <h3>当前条件下没有公司</h3>
                    <button className="secondary" onClick={reset}>
                      清除筛选
                    </button>
                  </section>
                )}
                {!own && board && !canAdd && (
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
                  run(() => saveWatchGrid(activeRow.entry.symbol, plan))
                }
                onAsk={() => {
                  setExpanded(null);
                  ask(activeRow);
                }}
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
                      await deleteWatch(activeRow.entry.symbol);
                      setExpanded(null);
                      return getWatchBoard();
                    });
                }}
              />
            )}
            {open && (
              <Drawer
                busy={busy}
                dirty={dirty}
                onClose={() => {
                  setOpen(false);
                  setDirty(false);
                  onSaved();
                }}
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
                      <select
                        aria-label="从已有持仓选择"
                        value=""
                        onChange={(e) => {
                          const h = holdings.find(
                            (h) => h.id === e.target.value,
                          );
                          if (h) {
                            setForm({
                              ...form,
                              symbol: canonical(h.symbol),
                              name: h.name,
                            });
                            setDirty(true);
                            onEdited();
                          }
                        }}
                      >
                        <option value="">手动填写或选择持仓</option>
                        {holdings.map((h) => (
                          <option key={h.id} value={h.id}>
                            {h.name} · {h.symbol}
                          </option>
                        ))}
                      </select>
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
                    <Input.TextArea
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
            onAsk={onAsk}
            onInspectWatch={inspectFromCalendar}
          />
        </div>
>>>>>>> main
      )}
    </div>
  );
}
