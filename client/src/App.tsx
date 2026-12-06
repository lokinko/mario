import { lazy, useCallback, useEffect, useMemo, useRef, useState } from "react";
import * as Icons from "lucide-react";
import * as Nav from "./app/navigation";
import * as Preload from "./app/preload";
import { useActivityTracking } from "./app/useActivityTracking";
import { useApplicationData } from "./app/useApplicationData";
import { useDisplayPreferences } from "./app/useDisplayPreferences";
import { DisplayPreferences } from "./components/DisplayPreferences";
import {
  Act,
  AmountPrivacy,
  ApplicationSkeleton,
  Callout,
  DeferredPage,
  DraftProtection,
  PageHeader,
  Tabs,
} from "./components/ui";
import { DailyTracking } from "./features/portfolio/DailyTracking";
import type { FactsSection } from "./features/portfolio/MyFacts";
import {
  dividendQuestionParam,
  dividendQuestionSymbol,
} from "./features/watch/dividend-preview/route";
const BuyWatch = lazy(Preload.loadBuyWatch),
  DailyReviewPage = lazy(Preload.loadDailyReview),
  EvidenceWorkbench = lazy(Preload.loadEvidenceWorkbench),
  MyFacts = lazy(Preload.loadMyFacts),
  Advisor = lazy(Preload.loadAdvisor),
  InvestmentMethodology = lazy(Preload.loadInvestmentMethodology),
  ModelSettings = lazy(Preload.loadModelSettings),
  ServerData = lazy(Preload.loadServerData);
const SYNC_LABELS = {
  waiting: "等待同步",
  syncing: "正在同步",
  synced: "已同步",
  offline: "连接中断",
  paused: "同步暂停",
  attention: "同步需处理",
};
const keepAliveViews = new Set<Nav.View>([
  "watch",
  "dailyReview",
  "facts",
  "settings",
]);
function App() {
  const display = useDisplayPreferences(),
    [view, setView] = useState<Nav.View>(Nav.initialView);
  useActivityTracking(view === "dailyReview" ? "review" : view);
  const [advisorVisited, setAdvisorVisited] = useState(
      () => Nav.initialView() === "advisor",
    ),
    app = useApplicationData(view),
    [visitedState, setVisitedState] = useState<{
      revision: number;
      views: Set<Nav.View>;
    }>(() => ({
      revision: app.remoteViewRevision,
      views: new Set([Nav.initialView()]),
    }));
  const remoteRevRef = useRef(app.remoteViewRevision);
  remoteRevRef.current = app.remoteViewRevision;
  const visitedViews = useMemo(
    () =>
      visitedState.revision === app.remoteViewRevision
        ? visitedState.views
        : new Set<Nav.View>([view]),
    [visitedState, app.remoteViewRevision, view],
  );
  const draftProtection = useMemo(
    () => ({ markEdited: app.markEdited, clearDraft: app.clearDraft }),
    [app.markEdited, app.clearDraft],
  );
  const [pendingQuestion, setPendingQuestion] = useState<
    { id: number; question: string } | undefined
  >(() => {
    const sym = dividendQuestionSymbol(window.location.search);
    return sym && view === "advisor"
      ? {
          id: 0,
          question: `请研究 A 股 ${sym} 的现金分红。核对最新公司公告，分别列出已实施分红和仍在预案阶段的分红。按同一报告期比较每 10 股税前派息，并结合财报查分红变化的原因、现金来源和可持续性。注明数据日期、出处和尚待核查的问题。`,
        }
      : undefined;
  });
  const qId = useRef(0),
    acceptQuestion = useCallback((id: number) => {
      if (id === 0) {
        const url = new URL(window.location.href);
        url.searchParams.delete(dividendQuestionParam);
        url.hash = "advisor";
        window.history.replaceState(null, "", url);
      }
      setPendingQuestion((c) => (c?.id === id ? undefined : c));
    }, []);
  const [notice, setNotice] = useState<{
      msg: string;
      tone: "success" | "danger";
    }>({ msg: "", tone: "success" }),
    noticeTimer = useRef<number | undefined>(undefined);
  useEffect(() => () => clearTimeout(noticeTimer.current), []);
  const [mobileNavOpen, setMobileNavOpen] = useState(false),
    [factsSection, setFactsSection] = useState<FactsSection>("holdings"),
    menuTrigger = useRef<HTMLButtonElement>(null),
    sidebarRef = useRef<HTMLElement>(null),
    mainRef = useRef<HTMLElement>(null),
    focusAfterNav = useRef(false),
    currentView = useRef(view);
  currentView.current = view;
  useEffect(() => {
    if (!mobileNavOpen) return;
    const prev = document.body.style.overflow;
    document.body.style.overflow = "hidden";
    const t = window.setTimeout(() =>
      sidebarRef.current?.querySelector<HTMLButtonElement>("button")?.focus(),
    );
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setMobileNavOpen(false);
      if (e.key !== "Tab") return;
      const btns = [
        ...(sidebarRef.current?.querySelectorAll<HTMLButtonElement>("button") ??
          []),
      ];
      if (e.shiftKey && document.activeElement === btns[0])
        (e.preventDefault(), btns.at(-1)?.focus());
      else if (!e.shiftKey && document.activeElement === btns.at(-1))
        (e.preventDefault(), btns[0]?.focus());
    };
    window.addEventListener("keydown", onKey);
    return () => (
      clearTimeout(t),
      (document.body.style.overflow = prev),
      window.removeEventListener("keydown", onKey),
      menuTrigger.current?.focus()
    );
  }, [mobileNavOpen]);
  useEffect(() => {
    const onResize = () => window.innerWidth > 900 && setMobileNavOpen(false);
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, []);
  const flash = useCallback(
    (msg: string, tone: "success" | "danger" = "success") => {
      clearTimeout(noticeTimer.current);
      setNotice({ msg, tone });
      if (tone === "success")
        noticeTimer.current = window.setTimeout(
          () => setNotice({ msg: "", tone: "success" }),
          2400,
        );
    },
    [],
  );
  const refreshForNewDay = useCallback(
    () =>
      void app
        .loadRemoteData(true)
        .catch(() =>
          flash("今日汇率已检查，页面暂时刷新失败，请稍后重试。", "danger"),
        ),
    [app.loadRemoteData, flash],
  );
  const changeView = useCallback(
    (next: Nav.View) => {
      const leaving = currentView.current;
      if (next === leaving) return true;
      const hadDraft = leaving !== "advisor" && app.hasDraft();
      if (
        hadDraft &&
        !window.confirm("有未保存的修改，离开当前页面会丢弃输入。确认离开？")
      )
        return false;
      app.clearDraft();
      currentView.current = next;
      focusAfterNav.current = true;
      setView(next);
      const revision = remoteRevRef.current;
      setVisitedState((prev) => {
        const set =
          prev.revision === revision
            ? new Set(prev.views)
            : new Set<Nav.View>([leaving]);
        if (hadDraft) set.delete(leaving);
        if (keepAliveViews.has(next)) set.add(next);
        return { revision, views: set };
      });
      if (next === "advisor") setAdvisorVisited(true);
      setMobileNavOpen(false);
      window.scrollTo({ top: 0, behavior: "auto" });
      return true;
    },
    [app.clearDraft, app.hasDraft],
  );
  const navigate = useCallback(
    (next: Nav.View) => {
      const changed = currentView.current !== next;
      if (!changeView(next)) return false;
      setMobileNavOpen(false);
      if (changed) window.history.pushState(null, "", `#${next}`);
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
      setPendingQuestion({ id: ++qId.current, question });
    },
    [navigate],
  );
  useEffect(() => {
    const follow = () =>
      !changeView(Nav.initialView()) &&
      window.history.replaceState(null, "", `#${currentView.current}`);
    window.addEventListener("hashchange", follow);
    window.addEventListener("popstate", follow);
    return () => (
      window.removeEventListener("hashchange", follow),
      window.removeEventListener("popstate", follow)
    );
  }, [changeView]);
  useEffect(() => {
    if (!focusAfterNav.current || app.loading || !mainRef.current) return;
    focusAfterNav.current = false;
    mainRef.current.focus({ preventScroll: true });
  }, [view, app.loading]);
  if (app.loading) return <ApplicationSkeleton />;
  if (app.startupError || !app.snapshot)
    return (
      <div className="center-screen service-error">
        <Icons.AlertTriangle size={28} />
        <strong>服务暂不可用</strong>
        <span>请检查服务是否运行，然后重试。</span>
        <Act c="primary" on={app.loadApplication}>
          重新连接
        </Act>
        <small>{app.startupError}</small>
      </div>
    );
  const serverDataEl = (
    <ServerData
      flash={flash}
      onRestore={app.refreshInvestmentData}
      autoState={app.syncState}
      onRetryAuto={app.retrySync}
    />
  );
  const preloadProps = (id: Nav.View) => ({
    onMouseEnter: () => Preload.preloadView(id),
    onFocus: () => Preload.preloadView(id),
    onClick: () => navigate(id),
  });
  return (
    <DraftProtection.Provider value={draftProtection}>
      <AmountPrivacy.Provider value={display.maskAmounts}>
        <div className="app-shell">
          {mobileNavOpen && (
            <Act
              c="nav-backdrop"
              label="收起导航"
              tabIndex={-1}
              on={() => setMobileNavOpen(false)}
            />
          )}
          <aside
            ref={sidebarRef}
            id="main-navigation"
            aria-label="主导航"
            role={mobileNavOpen ? "dialog" : undefined}
            aria-modal={mobileNavOpen || undefined}
            className={`sidebar ${mobileNavOpen ? "mobile-open" : ""}`}
            onTransitionEnd={(e) =>
              mobileNavOpen &&
              e.propertyName === "transform" &&
              !sidebarRef.current?.contains(document.activeElement) &&
              sidebarRef.current
                ?.querySelector<HTMLButtonElement>("button")
                ?.focus()
            }
          >
            <div className="brand">
              <div className="brand-mark">
                <img src={`${import.meta.env.BASE_URL}mario-mark.svg`} alt="" />
              </div>
              <div>
                <strong>mario</strong>
                <span>个人投资工作台</span>
              </div>
              <Act
                c="mobile-menu"
                label="关闭导航"
                aria-expanded={mobileNavOpen}
                on={() => setMobileNavOpen((o) => !o)}
              >
                <Icons.X size={21} />
              </Act>
            </div>
            <nav>
              {Nav.navGroups.map((g) => (
                <div className="nav-group" key={g.caption}>
                  <p className="nav-caption">{g.caption}</p>
                  {g.items.map((item) => (
                    <button
                      key={item.id}
                      aria-current={view === item.id ? "page" : undefined}
                      className={`${view === item.id ? "active" : ""} ${Nav.mobileTabs.some((t) => t.id === item.id) ? "in-tabbar" : ""}`}
                      {...preloadProps(item.id)}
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
                {...preloadProps("settings")}
              >
                <Icons.Settings2 size={18} /> 设置
              </button>
            </div>
          </aside>
          <main
            ref={mainRef}
            tabIndex={-1}
            aria-label={Nav.viewLabels[view]}
            inert={mobileNavOpen}
            onChangeCapture={(e) =>
              !(e.target as HTMLElement).closest(
                "[data-presentation], [data-draft-scope]",
              ) && app.markEdited()
            }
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
                <Icons.ChevronRight size={14} aria-hidden="true" />
                <strong>{Nav.viewLabels[view]}</strong>
              </div>
              <div className="workspace-bar-actions">
                {["offline", "attention", "paused", "syncing"].includes(
                  app.syncState.phase,
                ) && (
                  <Act
                    c={`workspace-sync sync-${app.syncState.phase}`}
                    label={`${app.syncState.message}，重试同步`}
                    title={app.syncState.message}
                    on={() =>
                      app.syncState.phase !== "syncing" && app.retrySync()
                    }
                  >
                    <span className="sync-indicator" aria-hidden="true" />
                    {SYNC_LABELS[app.syncState.phase]}
                  </Act>
                )}
                <Act
                  c={`workspace-privacy ${display.maskAmounts ? "is-masked" : ""}`}
                  data-presentation="true"
                  aria-pressed={display.maskAmounts}
                  label={display.maskAmounts ? "显示金额" : "隐藏金额"}
                  title="隐藏页面和读屏中的金额，复制和导出仍包含真实数据"
                  on={() => display.setMaskAmounts(!display.maskAmounts)}
                >
                  {display.maskAmounts ? (
                    <Icons.EyeOff size={15} />
                  ) : (
                    <Icons.Eye size={15} />
                  )}
                  <span>{display.maskAmounts ? "显示金额" : "隐藏金额"}</span>
                </Act>
              </div>
            </header>
            <DailyTracking onNewDay={refreshForNewDay} />
            {app.remotePending && (
              <div className="remote-update-notice" role="status">
                其他设备的资料已同步，当前输入暂时保留。
                <Act
                  c="secondary"
                  on={() => {
                    if (
                      app.hasDraft() &&
                      !window.confirm(
                        "查看最新资料会重载当前表单，未保存的输入将丢弃。可先复制需要保留的内容。继续？",
                      )
                    )
                      return;
                    void app
                      .acceptRemoteData()
                      .catch((e) => flash(String(e), "danger"));
                  }}
                >
                  查看最新资料
                </Act>
              </div>
            )}
            {notice.msg && (
              <div
                className="toast"
                role={notice.tone === "danger" ? "alert" : "status"}
              >
                {notice.tone === "danger" ? (
                  <Icons.XCircle size={16} />
                ) : (
                  <Icons.Check size={16} />
                )}
                {notice.msg}
                <Act
                  c="icon-button"
                  label="关闭消息"
                  on={() => setNotice({ msg: "", tone: "success" })}
                >
                  <Icons.X size={16} />
                </Act>
              </div>
            )}
            {app.modelError && (view === "advisor" || view === "settings") && (
              <Callout tone="danger">
                模型配置暂时不可用，资料与复盘不受影响。
                <Act on={app.loadApplication}>重试</Act>
              </Callout>
            )}
            {visitedViews.has("dailyReview") && (
              <div hidden={view !== "dailyReview"}>
                <DeferredPage>
                  <DailyReviewPage
                    key={app.remoteViewRevision}
                    active={view === "dailyReview"}
                    snapshot={app.snapshot}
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
                    key={app.remoteViewRevision}
                    active={view === "watch"}
                    snapshot={app.snapshot}
                    onAsk={startAnalysis}
                    flash={flash}
                    onEdited={app.markEdited}
                    onSaved={app.clearDraft}
                  />
                </DeferredPage>
              </div>
            )}
            {visitedViews.has("facts") && (
              <div hidden={view !== "facts"}>
                <DeferredPage>
                  <MyFacts
                    key={app.remoteViewRevision}
                    active={view === "facts"}
                    dataRevision={app.dataRevision}
                    snapshot={app.snapshot}
                    onUpdate={app.setSnapshot}
                    flash={flash}
                    section={factsSection}
                    onSectionChange={setFactsSection}
                    onSaved={app.clearDraft}
                  />
                </DeferredPage>
              </div>
            )}
            {(view === "evidence" || view === "methodology") && (
              <DeferredPage key={view}>
                {view === "evidence" && (
                  <EvidenceWorkbench
                    key={app.remoteViewRevision}
                    snapshot={app.snapshot}
                    onAsk={startAnalysis}
                    flash={flash}
                  />
                )}
                {view === "methodology" && (
                  <InvestmentMethodology
                    key={app.remoteViewRevision}
                    flash={flash}
                    onSaved={app.clearDraft}
                    onEdited={app.markEdited}
                  />
                )}
              </DeferredPage>
            )}
            {visitedViews.has("settings") && (
              <div hidden={view !== "settings"}>
                <DeferredPage>
                  {app.model ? (
                    <ModelSettings
                      key={app.remoteViewRevision}
                      displaySettings={<DisplayPreferences {...display} />}
                      accountSettings={serverDataEl}
                      model={app.model}
                      onUpdate={app.setModel}
                      onSaved={app.clearDraft}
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
                            children: serverDataEl,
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
            {app.model && advisorVisited && (
              <div hidden={view !== "advisor"}>
                <DeferredPage>
                  <Advisor
                    key={app.dataRevision}
                    active={view === "advisor"}
                    model={app.model}
                    onOpenSettings={openSettings}
                    pendingQuestion={pendingQuestion}
                    onQuestionAccepted={acceptQuestion}
                  />
                </DeferredPage>
              </div>
            )}
            {view === "advisor" && !app.model && !app.modelError && (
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
            {Nav.mobileTabs.map((t) => (
              <button
                key={t.id}
                className={view === t.id ? "active" : ""}
                aria-current={view === t.id ? "page" : undefined}
                {...preloadProps(t.id)}
              >
                <t.icon size={22} aria-hidden="true" />
                <span>{t.label}</span>
              </button>
            ))}
            <button
              ref={menuTrigger}
              className={
                Nav.mobileTabs.some((t) => t.id === view) ? "" : "active"
              }
              aria-label="更多"
              aria-expanded={mobileNavOpen}
              aria-controls="main-navigation"
              onClick={() => setMobileNavOpen(true)}
            >
              <Icons.Ellipsis size={22} aria-hidden="true" />
              <span>更多</span>
            </button>
          </nav>
        </div>
      </AmountPrivacy.Provider>
    </DraftProtection.Provider>
  );
}
export default App;
