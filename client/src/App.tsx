import { Tabs } from "antd";
import { Callout } from "./components/Callout";
import { DailyTracking } from "./features/portfolio/DailyTracking";
import { useApplicationData } from "./app/useApplicationData";
import { lazy, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { DraftProtection } from "./components/DraftProtection";
import {
  AlertTriangle,
  Check,
  Ellipsis,
  Eye,
  EyeOff,
  Settings2,
  XCircle,
  X,
  ChevronRight,
} from "lucide-react";
import {
  View,
  initialView,
  mobileTabs,
  navGroups,
  viewLabels,
} from "./app/navigation";
import type { FactsSection } from "./features/portfolio/MyFacts";
import { DeferredPage } from "./components/DeferredPage";
import { PageHeader } from "./components/PageHeader";
import { AmountPrivacy } from "./components/AmountPrivacy";
import { useDisplayPreferences } from "./app/useDisplayPreferences";
import { DisplayPreferences } from "./components/DisplayPreferences";
import { ApplicationSkeleton } from "./components/Skeleton";
import { useActivityTracking } from "./app/useActivityTracking";
import {
  dividendQuestionParam,
  dividendQuestionSymbol,
} from "./features/watch/dividend-preview/route";
import {
  loadAdvisor,
  loadBuyWatch,
  loadDailyReview,
  loadEvidenceWorkbench,
  loadInvestmentMethodology,
  loadModelSettings,
  loadMyFacts,
  loadServerData,
  preloadView,
} from "./app/preload";

const BuyWatch = lazy(loadBuyWatch);
const DailyReviewPage = lazy(loadDailyReview);
const EvidenceWorkbench = lazy(loadEvidenceWorkbench);
const MyFacts = lazy(loadMyFacts);
const Advisor = lazy(loadAdvisor);
const InvestmentMethodology = lazy(loadInvestmentMethodology);
const ModelSettings = lazy(loadModelSettings);
const ServerData = lazy(loadServerData);

const syncLabels = {
  waiting: "等待同步",
  syncing: "正在同步",
  synced: "已同步",
  offline: "连接中断",
  paused: "同步暂停",
  attention: "同步需处理",
};

const keepAliveViews = new Set<View>([
  "watch",
  "dailyReview",
  "facts",
  "settings",
]);

function App() {
  const display = useDisplayPreferences();
  const [view, setView] = useState<View>(initialView);
  useActivityTracking(view === "dailyReview" ? "review" : view);
  const [advisorVisited, setAdvisorVisited] = useState(
    () => initialView() === "advisor",
  );
  const {
    snapshot,
    setSnapshot,
    model,
    setModel,
    modelError,
    loading,
    startupError,
    remotePending,
    remoteViewRevision,
    dataRevision,
    syncState,
    loadApplication,
    loadRemoteData,
    acceptRemoteData,
    refreshInvestmentData,
    hasDraft,
    markEdited,
    clearDraft,
    retrySync,
  } = useApplicationData(view);
  const [visitedState, setVisitedState] = useState<{
    revision: number;
    views: Set<View>;
  }>(() => ({
    revision: remoteViewRevision,
    views: new Set([initialView()]),
  }));
  const remoteViewRevisionRef = useRef(remoteViewRevision);
  remoteViewRevisionRef.current = remoteViewRevision;
  const visitedViews = useMemo(
    () =>
      visitedState.revision === remoteViewRevision
        ? visitedState.views
        : new Set<View>([view]),
    [visitedState, remoteViewRevision, view],
  );
  const draftProtection = useMemo(
    () => ({ markEdited, clearDraft }),
    [markEdited, clearDraft],
  );
  const [pendingQuestion, setPendingQuestion] = useState<
    { id: number; question: string } | undefined
  >(() => {
    const symbol = dividendQuestionSymbol(window.location.search);
    if (!symbol || view !== "advisor") return undefined;
    return {
      id: 0,
      question: `请研究 A 股 ${symbol} 的现金分红。核对最新公司公告，分别列出已实施分红和仍在预案阶段的分红。按同一报告期比较每 10 股税前派息，并结合财报查分红变化的原因、现金来源和可持续性。注明数据日期、出处和尚待核查的问题。`,
    };
  });
  const questionId = useRef(0);
  const acceptQuestion = useCallback((id: number) => {
    if (id === 0) {
      const url = new URL(window.location.href);
      url.searchParams.delete(dividendQuestionParam);
      url.hash = "advisor";
      window.history.replaceState(null, "", url);
    }
    setPendingQuestion((current) => (current?.id === id ? undefined : current));
  }, []);
  const [notice, setNotice] = useState("");
  const [noticeTone, setNoticeTone] = useState<"success" | "danger">("success");
  const noticeTimer = useRef<ReturnType<typeof window.setTimeout> | undefined>(
    undefined,
  );
  useEffect(() => () => window.clearTimeout(noticeTimer.current), []);
  const [mobileNavOpen, setMobileNavOpen] = useState(false);
  const [factsSection, setFactsSection] = useState<FactsSection>("holdings");
  const menuTrigger = useRef<HTMLButtonElement>(null);
  const sidebarRef = useRef<HTMLElement>(null);
  const mainRef = useRef<HTMLElement>(null);
  const focusAfterNavigation = useRef(false);
  useEffect(() => {
    if (!mobileNavOpen) return;
    const previousOverflow = document.body.style.overflow;
    document.body.style.overflow = "hidden";
    const focusTimer = window.setTimeout(() =>
      sidebarRef.current?.querySelector<HTMLButtonElement>("button")?.focus(),
    );
    const keyboard = (event: KeyboardEvent) => {
      if (event.key === "Escape") setMobileNavOpen(false);
      if (event.key !== "Tab") return;
      const controls = Array.from(
        sidebarRef.current?.querySelectorAll<HTMLButtonElement>("button") ?? [],
      );
      const first = controls[0],
        last = controls.at(-1);
      if (event.shiftKey && document.activeElement === first) {
        event.preventDefault();
        last?.focus();
      } else if (!event.shiftKey && document.activeElement === last) {
        event.preventDefault();
        first?.focus();
      }
    };
    window.addEventListener("keydown", keyboard);
    return () => {
      clearTimeout(focusTimer);
      document.body.style.overflow = previousOverflow;
      window.removeEventListener("keydown", keyboard);
      menuTrigger.current?.focus();
    };
  }, [mobileNavOpen]);
  useEffect(() => {
    const resize = () => {
      if (window.innerWidth > 900) setMobileNavOpen(false);
    };
    window.addEventListener("resize", resize);
    return () => window.removeEventListener("resize", resize);
  }, []);
  const currentView = useRef(view);
  currentView.current = view;

  const refreshForNewDay = useCallback(() => {
    void loadRemoteData(true).catch(() => {
      window.clearTimeout(noticeTimer.current);
      setNoticeTone("danger");
      setNotice("今日汇率已检查，页面暂时刷新失败，请稍后重试。");
    });
  }, [loadRemoteData]);

  const flash = useCallback(
    (message: string, tone: "success" | "danger" = "success") => {
      setNoticeTone(tone);
      window.clearTimeout(noticeTimer.current);
      setNotice(message);
      if (tone === "success")
        noticeTimer.current = window.setTimeout(() => setNotice(""), 2400);
    },
    [],
  );

  const changeView = useCallback(
    (nextView: View) => {
      const leaving = currentView.current;
      if (nextView === leaving) return true;
      const hadDraft = leaving !== "advisor" && hasDraft();
      if (
        hadDraft &&
        !window.confirm("有未保存的修改，离开当前页面会丢弃输入。确认离开？")
      )
        return false;
      clearDraft();
      // History navigation may deliver both popstate and hashchange before render.
      currentView.current = nextView;
      focusAfterNavigation.current = true;
      setView(nextView);
      const revision = remoteViewRevisionRef.current;
      setVisitedState((prev) => {
        const next =
          prev.revision === revision
            ? new Set(prev.views)
            : new Set<View>([leaving]);
        if (hadDraft) next.delete(leaving);
        if (keepAliveViews.has(nextView)) next.add(nextView);
        return { revision, views: next };
      });
      if (nextView === "advisor") setAdvisorVisited(true);
      setMobileNavOpen(false);
      window.scrollTo({ top: 0, behavior: "auto" });
      return true;
    },
    [clearDraft, hasDraft],
  );

  const navigate = useCallback(
    (nextView: View) => {
      const changed = currentView.current !== nextView;
      if (!changeView(nextView)) return false;
      setMobileNavOpen(false);
      if (changed) window.history.pushState(null, "", `#${nextView}`);
      return true;
    },
    [changeView],
  );

  const openSettings = useCallback(() => {
    navigate("settings");
  }, [navigate]);

  const startAnalysis = useCallback(
    (question: string) => {
      if (!navigate("advisor")) return;
      setPendingQuestion({ id: ++questionId.current, question });
    },
    [navigate],
  );

  useEffect(() => {
    const followLocation = () => {
      if (!changeView(initialView()))
        window.history.replaceState(null, "", `#${currentView.current}`);
    };
    window.addEventListener("hashchange", followLocation);
    window.addEventListener("popstate", followLocation);
    return () => {
      window.removeEventListener("hashchange", followLocation);
      window.removeEventListener("popstate", followLocation);
    };
  }, [changeView]);

  useEffect(() => {
    if (!focusAfterNavigation.current || loading || !mainRef.current) return;
    focusAfterNavigation.current = false;
    mainRef.current.focus({ preventScroll: true });
  }, [view, loading]);

  if (loading) {
    return <ApplicationSkeleton />;
  }

  if (startupError || !snapshot) {
    return (
      <div className="center-screen service-error">
        <AlertTriangle size={28} />
        <strong>服务暂不可用</strong>
        <span>请检查服务是否运行，然后重试。</span>
        <button className="primary" onClick={loadApplication}>
          重新连接
        </button>
        <small>{startupError}</small>
      </div>
    );
  }

  const showSyncBadge =
    syncState.phase === "offline" ||
    syncState.phase === "attention" ||
    syncState.phase === "paused" ||
    syncState.phase === "syncing";

  const content = (
    <div className="app-shell">
      {mobileNavOpen && (
        <button
          className="nav-backdrop"
          aria-label="收起导航"
          onClick={() => setMobileNavOpen(false)}
          tabIndex={-1}
        />
      )}
      <aside
        ref={sidebarRef}
        onTransitionEnd={(event) => {
          if (
            mobileNavOpen &&
            event.propertyName === "transform" &&
            !sidebarRef.current?.contains(document.activeElement)
          )
            sidebarRef.current
              ?.querySelector<HTMLButtonElement>("button")
              ?.focus();
        }}
        id="main-navigation"
        aria-label="主导航"
        role={mobileNavOpen ? "dialog" : undefined}
        aria-modal={mobileNavOpen || undefined}
        className={`sidebar ${mobileNavOpen ? "mobile-open" : ""}`}
      >
        <div className="brand">
          <div className="brand-mark">
            <img src={`${import.meta.env.BASE_URL}mario-mark.svg`} alt="" />
          </div>
          <div>
            <strong>mario</strong>
            <span>个人投资工作台</span>
          </div>
          <button
            className="mobile-menu"
            type="button"
            aria-label="关闭导航"
            aria-expanded={mobileNavOpen}
            onClick={() => setMobileNavOpen((open) => !open)}
          >
            <X size={21} />
          </button>
        </div>

        <nav>
          {navGroups.map((group) => (
            <div className="nav-group" key={group.caption}>
              <p className="nav-caption">{group.caption}</p>
              {group.items.map((item) => (
                <button
                  key={item.id}
                  aria-current={view === item.id ? "page" : undefined}
                  className={[
                    view === item.id ? "active" : "",
                    mobileTabs.some((tab) => tab.id === item.id)
                      ? "in-tabbar"
                      : "",
                  ].join(" ")}
                  onMouseEnter={() => preloadView(item.id)}
                  onFocus={() => preloadView(item.id)}
                  onClick={() => navigate(item.id)}
                >
                  <item.icon size={18} />
                  {item.label}
                </button>
              ))}
            </div>
          ))}
        </nav>

        <div className="sidebar-spacer" />
        <div className="sidebar-footer">
          <button
            className={`settings-link ${view === "settings" ? "active" : ""}`}
            aria-current={view === "settings" ? "page" : undefined}
            onMouseEnter={() => preloadView("settings")}
            onFocus={() => preloadView("settings")}
            onClick={() => navigate("settings")}
          >
            <Settings2 size={18} /> 设置
          </button>
        </div>
      </aside>

      <main
        ref={mainRef}
        tabIndex={-1}
        aria-label={viewLabels[view]}
        inert={mobileNavOpen}
        onChangeCapture={(event) => {
          if (
            !(event.target as HTMLElement).closest(
              "[data-presentation], [data-draft-scope]",
            )
          )
            markEdited();
        }}
      >
        <header className="workspace-bar workspace-context">
          <div className="workspace-location">
            <span className="workspace-home">个人工作台</span>
            <img
              className="workspace-mark"
              src={`${import.meta.env.BASE_URL}mario-mark.svg`}
              alt=""
              width="26"
              height="26"
            />
            <ChevronRight size={14} aria-hidden="true" />
            <strong>{viewLabels[view]}</strong>
          </div>
          <div className="workspace-bar-actions">
            {showSyncBadge && (
              <button
                className={`workspace-sync sync-${syncState.phase}`}
                type="button"
                aria-label={`${syncState.message}，重试同步`}
                title={syncState.message}
                onClick={() =>
                  syncState.phase === "syncing" ? undefined : retrySync()
                }
              >
                <span className="sync-indicator" aria-hidden="true" />
                {syncLabels[syncState.phase]}
              </button>
            )}
            <button
              type="button"
              className={`workspace-privacy ${display.maskAmounts ? "is-masked" : ""}`}
              data-presentation="true"
              aria-pressed={display.maskAmounts}
              aria-label={display.maskAmounts ? "显示金额" : "隐藏金额"}
              title="隐藏页面和读屏中的金额，复制和导出仍包含真实数据"
              onClick={() => display.setMaskAmounts(!display.maskAmounts)}
            >
              {display.maskAmounts ? <EyeOff size={15} /> : <Eye size={15} />}
              <span>{display.maskAmounts ? "显示金额" : "隐藏金额"}</span>
            </button>
          </div>
        </header>
        <DailyTracking onNewDay={refreshForNewDay} />
        {remotePending && (
          <div className="remote-update-notice" role="status">
            其他设备的资料已同步，当前输入暂时保留。
            <button
              className="secondary"
              onClick={() => {
                if (
                  hasDraft() &&
                  !window.confirm(
                    "查看最新资料会重载当前表单，未保存的输入将丢弃。可先复制需要保留的内容。继续？",
                  )
                )
                  return;
                void acceptRemoteData().catch((error) =>
                  flash(String(error), "danger"),
                );
              }}
            >
              查看最新资料
            </button>
          </div>
        )}
        {notice && (
          <div
            className="toast"
            role={noticeTone === "danger" ? "alert" : "status"}
          >
            {noticeTone === "danger" ? (
              <XCircle size={16} />
            ) : (
              <Check size={16} />
            )}
            {notice}
            <button
              className="icon-button"
              aria-label="关闭消息"
              onClick={() => setNotice("")}
            >
              <X size={16} />
            </button>
          </div>
        )}
        {modelError && (view === "advisor" || view === "settings") && (
          <Callout tone="danger">
            模型配置暂时不可用，资料与复盘不受影响。
            <button onClick={loadApplication}>重试</button>
          </Callout>
        )}
        {visitedViews.has("dailyReview") && (
          <div hidden={view !== "dailyReview"}>
            <DeferredPage>
              <DailyReviewPage
                key={remoteViewRevision}
                active={view === "dailyReview"}
                snapshot={snapshot}
                onAsk={startAnalysis}
                onOpenSettings={openSettings}
                flash={flash}
              />
            </DeferredPage>
          </div>
        )}
        {visitedViews.has("watch") && (
          <div hidden={view !== "watch"}>
            <DeferredPage>
              <BuyWatch
                key={remoteViewRevision}
                active={view === "watch"}
                snapshot={snapshot}
                onAsk={startAnalysis}
                flash={flash}
                onEdited={markEdited}
                onSaved={clearDraft}
              />
            </DeferredPage>
          </div>
        )}
        {visitedViews.has("facts") && (
          <div hidden={view !== "facts"}>
            <DeferredPage>
              <MyFacts
                key={remoteViewRevision}
                active={view === "facts"}
                dataRevision={dataRevision}
                snapshot={snapshot}
                onUpdate={setSnapshot}
                flash={flash}
                section={factsSection}
                onSectionChange={setFactsSection}
                onSaved={clearDraft}
              />
            </DeferredPage>
          </div>
        )}
        {(view === "evidence" || view === "methodology") && (
          <DeferredPage key={view}>
            {view === "evidence" && (
              <EvidenceWorkbench
                key={remoteViewRevision}
                snapshot={snapshot}
                onAsk={startAnalysis}
                flash={flash}
              />
            )}
            {view === "methodology" && (
              <InvestmentMethodology
                key={remoteViewRevision}
                flash={flash}
                onSaved={clearDraft}
                onEdited={markEdited}
              />
            )}
          </DeferredPage>
        )}
        {visitedViews.has("settings") && (
          <div hidden={view !== "settings"}>
            <DeferredPage>
              {model ? (
                <ModelSettings
                  displaySettings={<DisplayPreferences {...display} />}
                  accountSettings={
                    <ServerData
                      flash={flash}
                      onRestore={refreshInvestmentData}
                      autoState={syncState}
                      onRetryAuto={retrySync}
                    />
                  }
                  key={remoteViewRevision}
                  model={model}
                  onUpdate={setModel}
                  onSaved={clearDraft}
                  flash={flash}
                />
              ) : (
                <div className="page narrow settings-page">
                  <PageHeader title="设置" />
                  <Tabs
                    aria-label="设置分区"
                    items={[
                      {
                        key: "account",
                        label: "账号与数据",
                        children: (
                          <ServerData
                            flash={flash}
                            onRestore={refreshInvestmentData}
                            autoState={syncState}
                            onRetryAuto={retrySync}
                          />
                        ),
                      },
                      {
                        key: "display",
                        label: "显示偏好",
                        children: <DisplayPreferences {...display} />,
                      },
                    ]}
                  />
                </div>
              )}
            </DeferredPage>
          </div>
        )}
        {model && advisorVisited && (
          <div hidden={view !== "advisor"}>
            <DeferredPage>
              <Advisor
                key={dataRevision}
                active={view === "advisor"}
                model={model}
                onOpenSettings={openSettings}
                pendingQuestion={pendingQuestion}
                onQuestionAccepted={acceptQuestion}
              />
            </DeferredPage>
          </div>
        )}
        {view === "advisor" && !model && !modelError && (
          <div className="center-screen">
            <p role="status">正在读取模型配置…</p>
          </div>
        )}
      </main>
      <nav
        className="mobile-tabbar"
        aria-label="快捷导航"
        inert={mobileNavOpen}
      >
        {mobileTabs.map((tab) => {
          const active = view === tab.id;
          return (
            <button
              key={tab.id}
              className={active ? "active" : ""}
              aria-current={active ? "page" : undefined}
              onMouseEnter={() => preloadView(tab.id)}
              onFocus={() => preloadView(tab.id)}
              onClick={() => navigate(tab.id)}
            >
              <tab.icon size={22} aria-hidden="true" />
              <span>{tab.label}</span>
            </button>
          );
        })}
        <button
          ref={menuTrigger}
          className={mobileTabs.some((tab) => tab.id === view) ? "" : "active"}
          aria-label="更多"
          aria-expanded={mobileNavOpen}
          aria-controls="main-navigation"
          onClick={() => setMobileNavOpen(true)}
        >
          <Ellipsis size={22} aria-hidden="true" />
          <span>更多</span>
        </button>
      </nav>
    </div>
  );
  return (
    <DraftProtection.Provider value={draftProtection}>
      <AmountPrivacy.Provider value={display.maskAmounts}>
        {content}
      </AmountPrivacy.Provider>
    </DraftProtection.Provider>
  );
}

export default App;
