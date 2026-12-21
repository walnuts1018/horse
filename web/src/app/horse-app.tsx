import { Dialog } from "@base-ui/react/dialog";
import { Popover } from "@base-ui/react/popover";
import { Link, Outlet, useNavigate, useRouterState } from "@tanstack/react-router";
import {
  ArrowLeftRight,
  AlertCircle,
  BookOpen,
  CloudUpload,
  ChevronLeft,
  ChevronRight,
  ClipboardCheck,
  Ellipsis,
  Home,
  LogOut,
  PieChart,
  Settings2,
  X,
  WifiOff,
} from "lucide-react";
import {
  Suspense,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";

import { createHousehold, isValidHouseholdName } from "../entities/household";
import { useCreateAndPostPurchase } from "../entities/purchase";
import { HorseSignIn, HouseholdSelection } from "../pages/access";
import { errorMessage, usePurchaseOutbox } from "../shared/lib";
import { LoadingState, Notice, useConfirm, type NoticeKind } from "../shared/ui";
import { householdPagePaths, type AppPage } from "./app-page";
import { GraphQLErrorBoundary } from "./graphql-error-boundary";
import { createUnsavedChangesRegistry, householdRouteContext } from "./household-route-context";
import { clearOfflineDraftScope, writeOfflineDraftScope } from "./model/offline-draft-scope";
import { useHouseholdNavigation } from "./model/use-household-navigation";
import { useHouseholdSession } from "./model/use-household-session";
import { usePendingInvitation } from "./model/use-pending-invitation";
import {
  shouldAutoNavigateAfterPurchase,
  usePurchaseOutboxSender,
} from "./model/use-purchase-outbox-sender";
import { useUnsavedChanges } from "./model/use-unsaved-changes";

import "./styles/horse-app-shell.css";

export { shouldAutoNavigateAfterPurchase };

const navigationItems = [
  { page: "home", label: "ホーム", icon: Home, to: householdPagePaths.home, mobile: "dock" },
  {
    page: "review",
    label: "確認",
    icon: ClipboardCheck,
    to: householdPagePaths.review,
    mobile: "dock",
  },
  {
    page: "ledger",
    label: "帳簿",
    icon: BookOpen,
    to: householdPagePaths.ledger,
    mobile: "dock",
  },
  {
    page: "settlement",
    label: "精算",
    icon: ArrowLeftRight,
    to: householdPagePaths.settlement,
    mobile: "dock",
  },
  {
    page: "analysis",
    label: "分析",
    icon: PieChart,
    to: householdPagePaths.analysis,
    mobile: "menu",
  },
  {
    page: "settings",
    label: "設定",
    icon: Settings2,
    to: householdPagePaths.settings,
    mobile: "menu",
  },
] as const;
type NavigationItem = (typeof navigationItems)[number];
const dockItems = navigationItems.filter(({ mobile }) => mobile === "dock");
const mobileMenuItems = navigationItems.filter(({ mobile }) => mobile === "menu");
const isMobileMenuPage = (page: AppPage) => mobileMenuItems.some((item) => item.page === page);

const numberFormat = new Intl.NumberFormat("ja-JP");

const mobileViewportQuery =
  "(width <= 760px), (height <= 480px) and (orientation: landscape) and (pointer: coarse)";

function subscribeToMobileViewport(callback: () => void) {
  const media = window.matchMedia(mobileViewportQuery);
  media.addEventListener("change", callback);
  return () => media.removeEventListener("change", callback);
}

function getMobileViewport(): boolean | null {
  return window.matchMedia(mobileViewportQuery).matches;
}

function getServerMobileViewport(): null {
  return null;
}

function SignInForCurrentLocation({
  pendingInvitation,
}: Pick<Parameters<typeof HorseSignIn>[0], "pendingInvitation">) {
  const returnTo = useRouterState({
    select: (state) => `${state.location.pathname}${state.location.searchStr}`,
  });
  return (
    <HorseSignIn
      loginHref={`/auth/login?returnTo=${encodeURIComponent(returnTo)}`}
      pendingInvitation={pendingInvitation}
    />
  );
}

export function App() {
  const navigate = useNavigate();
  const createAndPostPurchase = useCreateAndPostPurchase();
  const [unsavedChangesRegistry] = useState(createUnsavedChangesRegistry);
  const {
    householdId,
    page,
    pathname,
    navigateToHouseholdPage,
    navigateToPage,
    getCurrentPage,
    getCurrentHouseholdId,
    onNavigateToPurchase,
    onBackFromPurchase,
  } = useHouseholdNavigation(unsavedChangesRegistry);
  const hasUnsavedChanges = useUnsavedChanges(unsavedChangesRegistry);
  const isMobileViewport = useSyncExternalStore(
    subscribeToMobileViewport,
    getMobileViewport,
    getServerMobileViewport,
  );
  const [householdMenu, setHouseholdMenu] = useState(false);
  const [createOpen, setCreateOpen] = useState(false);
  const [newHouseholdName, setNewHouseholdName] = useState("");
  const [creatingHousehold, setCreatingHousehold] = useState(false);
  const [createError, setCreateError] = useState("");
  const createHouseholdInFlight = useRef(false);
  const createHouseholdCompleted = useRef(false);
  const householdSwitchRef = useRef<HTMLButtonElement>(null);
  const newHouseholdNameRef = useRef<HTMLInputElement>(null);
  const invalidHouseholdName = !!newHouseholdName.trim() && !isValidHouseholdName(newHouseholdName);
  const [notice, setNotice] = useState<{ message: string; kind: NoticeKind } | null>(null);
  const noticeTimeout = useRef<number | undefined>(undefined);
  const [loggingOut, setLoggingOut] = useState(false);
  const mainContentRef = useRef<HTMLElement>(null);
  const previousPathname = useRef(pathname);
  const focusMainContent = useCallback(() => {
    mainContentRef.current?.focus({ preventScroll: true });
  }, []);
  useEffect(() => {
    if (previousPathname.current === pathname) return;
    previousPathname.current = pathname;
    focusMainContent();
  }, [focusMainContent, pathname]);

  const showNotice = useCallback((message: string, kind: NoticeKind = "info") => {
    if (noticeTimeout.current !== undefined) window.clearTimeout(noticeTimeout.current);
    setNotice({ message, kind });
    noticeTimeout.current = window.setTimeout(() => setNotice(null), 3200);
  }, []);
  // アンマウント後にタイマーが発火してsetNoticeを呼ばないよう、保留中の通知タイマーを破棄する。
  useEffect(
    () => () => {
      if (noticeTimeout.current !== undefined) window.clearTimeout(noticeTimeout.current);
    },
    [],
  );

  const session = useHouseholdSession({
    householdId,
    page,
    getCurrentHouseholdId,
    navigateToHouseholdPage,
  });
  const {
    viewer,
    households,
    setHouseholds,
    household,
    redirectHouseholdId,
    householdUnavailable,
    householdLoading,
    householdLoadError,
    loading,
    error,
    refreshHousehold,
    updateHouseholdName,
    leaveHouseholdSession,
    retrySession,
    retryHousehold,
    selectHousehold,
  } = session;
  const onInvitationAccepted = useCallback(
    (acceptedHousehold: { id: string; name: string }) => {
      setHouseholdMenu(false);
      setHouseholds((current) => [
        acceptedHousehold,
        ...current.filter((item) => item.id !== acceptedHousehold.id),
      ]);
      navigateToHouseholdPage(acceptedHousehold.id, page);
      showNotice("家計簿に参加しました", "success");
    },
    [setHouseholds, navigateToHouseholdPage, page, showNotice],
  );
  const { pendingInvitation, acceptingInvitation, acceptInvitation, dismissPendingInvitation } =
    usePendingInvitation({
      unsavedChangesRegistry,
      onAccepted: onInvitationAccepted,
      showNotice,
    });
  const reopeningHousehold =
    pathname === "/" && !pendingInvitation ? redirectHouseholdId : undefined;
  useEffect(() => {
    if (reopeningHousehold) navigateToHouseholdPage(reopeningHousehold, "home", true);
  }, [reopeningHousehold, navigateToHouseholdPage]);
  const activeHousehold = household?.id === householdId ? household : null;
  useEffect(() => {
    if (
      loading ||
      error ||
      householdLoading ||
      householdLoadError ||
      !viewer ||
      !activeHousehold ||
      !households.some((item) => item.id === activeHousehold.id)
    )
      return;
    writeOfflineDraftScope(
      viewer.id,
      activeHousehold.id,
      undefined,
      activeHousehold.accounts.filter(({ poolId }) => Boolean(poolId)),
      activeHousehold.members.map(({ id, displayName: name }) => ({ id, name })),
    );
  }, [activeHousehold, error, householdLoadError, householdLoading, households, loading, viewer]);
  const outbox = usePurchaseOutbox(viewer?.id);
  const navigateToLedger = useCallback(
    (id: string) => navigateToHouseholdPage(id, "ledger"),
    [navigateToHouseholdPage],
  );
  const { onQueued: onPurchaseQueued, clearAutoNavigate } = usePurchaseOutboxSender({
    viewerId: viewer?.id,
    households,
    outbox,
    createAndPostPurchase,
    currentPage: getCurrentPage,
    currentHouseholdId: getCurrentHouseholdId,
    hasUnsavedChanges,
    refreshHousehold,
    navigateToLedger,
    showNotice,
  });
  const unsavedChangesRegistrationId = `household:${householdId ?? "none"}:page:${page}`;
  const reportUnsavedChanges = useCallback(
    (unsaved: boolean) => {
      unsavedChangesRegistry.report(unsavedChangesRegistrationId, unsaved);
      if (unsaved && (getCurrentPage() === "new" || getCurrentPage() === "draft")) {
        clearAutoNavigate();
      }
    },
    [unsavedChangesRegistrationId, unsavedChangesRegistry, getCurrentPage, clearAutoNavigate],
  );
  useEffect(
    () => () => unsavedChangesRegistry.clear(unsavedChangesRegistrationId),
    [unsavedChangesRegistrationId, unsavedChangesRegistry],
  );
  const currentOutbox = outbox.entries.filter(
    (entry) => entry.input.householdId === activeHousehold?.id,
  );
  const failedOutboxCount = currentOutbox.filter((entry) => entry.status === "FAILED").length;
  const pendingOutboxCount = currentOutbox.filter((entry) => entry.status === "PENDING").length;
  const hasOutboxEntries = failedOutboxCount > 0 || pendingOutboxCount > 0;
  const outboxSummary = [
    failedOutboxCount > 0 && `送信失敗 ${numberFormat.format(failedOutboxCount)}件`,
    pendingOutboxCount > 0 && `送信待ち ${numberFormat.format(pendingOutboxCount)}件`,
  ]
    .filter(Boolean)
    .join("・");
  const syncLabel = !outbox.online
    ? ["オフライン", outboxSummary].filter(Boolean).join("・")
    : outboxSummary;
  const SyncIcon = !outbox.online ? WifiOff : failedOutboxCount > 0 ? AlertCircle : CloudUpload;
  const compactSyncLabel = !outbox.online
    ? "オフライン"
    : failedOutboxCount > 0
      ? `送信失敗 ${numberFormat.format(failedOutboxCount)}`
      : `送信待ち ${numberFormat.format(pendingOutboxCount)}`;
  const syncPillContent = (
    <>
      <SyncIcon size={16} aria-hidden="true" />
      <span>{syncLabel}</span>
      <span className="sync-status-compact" aria-hidden="true">
        {compactSyncLabel}
      </span>
    </>
  );
  const browserTitle = activeHousehold ? `${pageTitle(page)} | Horse` : "家計簿 | Horse";
  useEffect(() => {
    document.title = browserTitle;
  }, [browserTitle]);

  const confirm = useConfirm();
  const logout = async () => {
    const dirtyIds = unsavedChangesRegistry.getDirtyIds();
    const hadUnsavedChanges = dirtyIds.length > 0;
    if (
      hadUnsavedChanges &&
      !(await confirm({
        title: "未保存の変更を破棄してログアウトしますか？",
        confirmLabel: "ログアウト",
        tone: "danger",
      }))
    )
      return;
    if (hadUnsavedChanges) unsavedChangesRegistry.clearAll();
    setLoggingOut(true);
    try {
      const response = await fetch("/auth/logout", {
        method: "POST",
        credentials: "include",
      });
      if (!response.ok) throw new Error("ログアウトできませんでした");
      // ログアウトが成功したときだけオフライン下書きのスコープを消す。
      // 失敗時に消すと、ログイン状態が続いているのにオフライン画面から下書きが見えなくなる。
      clearOfflineDraftScope();
      unsavedChangesRegistry.clearAll();
      window.location.reload();
    } catch (reason) {
      for (const id of dirtyIds) unsavedChangesRegistry.report(id, true);
      showNotice(errorMessage(reason), "error");
      setLoggingOut(false);
    }
  };
  const addHouseholdToMenu = (created: { id: string; name: string }) => {
    setHouseholds((current) => [created, ...current.filter((item) => item.id !== created.id)]);
  };
  const closeCreateHousehold = () => {
    setCreateOpen(false);
    setCreateError("");
    setNewHouseholdName("");
  };
  const createFromMenu = async () => {
    const name = newHouseholdName.trim();
    if (createHouseholdInFlight.current || !isValidHouseholdName(name)) return;
    const previousHouseholdId = getCurrentHouseholdId();
    const previousPage = getCurrentPage();
    const dirtyIds = new Set(unsavedChangesRegistry.getDirtyIds());
    if (
      dirtyIds.size &&
      !(await confirm({
        title: "未保存の変更を破棄して、新しい家計簿を作成しますか？",
        confirmLabel: "作成する",
        tone: "danger",
      }))
    )
      return;
    createHouseholdInFlight.current = true;
    setCreatingHousehold(true);
    setCreateError("");
    try {
      const created = await createHousehold({ name, memberNames: [] });
      addHouseholdToMenu(created);
      createHouseholdCompleted.current = true;
      closeCreateHousehold();
      if (getCurrentHouseholdId() === previousHouseholdId && getCurrentPage() === previousPage) {
        const alreadyConfirmed =
          dirtyIds.size > 0 && unsavedChangesRegistry.getDirtyIds().every((id) => dirtyIds.has(id));
        navigateToHouseholdPage(created.id, "home", false, alreadyConfirmed);
      }
    } catch (reason) {
      setCreateError(errorMessage(reason));
    } finally {
      createHouseholdInFlight.current = false;
      setCreatingHousehold(false);
    }
  };
  const onHouseholdLeft = useCallback(
    (leftHouseholdId: string) => {
      unsavedChangesRegistry.clearAll();
      const nextHouseholdId = leaveHouseholdSession(leftHouseholdId);
      if (nextHouseholdId) navigateToHouseholdPage(nextHouseholdId, "home", true, true);
      else void navigate({ to: "/", replace: true });
    },
    [leaveHouseholdSession, navigate, navigateToHouseholdPage, unsavedChangesRegistry],
  );
  const householdSwitch = useMemo(
    () => ({
      households,
      open: householdMenu,
      onOpenChange: setHouseholdMenu,
      onSelect: selectHousehold,
      triggerRef: householdSwitchRef,
      onCreate: () => {
        createHouseholdCompleted.current = false;
        setCreateOpen(true);
      },
    }),
    [householdMenu, households, selectHousehold],
  );
  const routeContext = useMemo(
    () => ({
      household: activeHousehold,
      householdSwitch,
      viewerId: viewer?.id ?? null,
      navigateToPage,
      onNavigateToPurchase,
      reportUnsavedChanges,
      onPurchaseQueued,
      onBackFromPurchase,
      refreshHousehold,
      updateHouseholdName,
      onHouseholdLeft,
      showNotice,
    }),
    [
      activeHousehold,
      householdSwitch,
      viewer?.id,
      navigateToPage,
      onNavigateToPurchase,
      reportUnsavedChanges,
      onPurchaseQueued,
      onBackFromPurchase,
      refreshHousehold,
      updateHouseholdName,
      onHouseholdLeft,
      showNotice,
    ],
  );

  if (loading)
    return (
      <output className="loading-screen">
        <div className="brand-mark" aria-hidden="true">
          h
        </div>
        <span className="loading-dot" aria-hidden="true" /> 家計簿を開いています
      </output>
    );
  if (error)
    return (
      <main className="auth-screen">
        <section className="auth-card">
          <h1>家計簿を読み込めませんでした</h1>
          <button
            type="button"
            className="button button-primary button-wide"
            onClick={retrySession}
          >
            再試行
          </button>
        </section>
      </main>
    );
  if (!viewer) return <SignInForCurrentLocation pendingInvitation={pendingInvitation} />;

  const navigationHouseholdId = households.some(({ id }) => id === householdId)
    ? householdId
    : undefined;
  const profile = (
    <div className="profile-row">
      <div>
        <b className="profile-name">{viewer.displayName}</b>
      </div>
      <button
        className="icon-button"
        type="button"
        aria-label={loggingOut ? "ログアウト中" : "ログアウト"}
        disabled={loggingOut}
        onClick={() => void logout()}
      >
        <LogOut size={16} aria-hidden="true" />
      </button>
    </div>
  );
  const sidebarContent = (
    <>
      <div className="sidebar-top">
        {navigationHouseholdId ? (
          <Link
            className="brand"
            to="/households/$householdId"
            params={{ householdId: navigationHouseholdId }}
          >
            <span className="brand-mark" aria-hidden="true">
              h
            </span>
            <span>Horse</span>
          </Link>
        ) : (
          <span className="brand">
            <span className="brand-mark" aria-hidden="true">
              h
            </span>
            <span>Horse</span>
          </span>
        )}
      </div>
      {navigationHouseholdId && (
        <nav className="main-nav" aria-label="メニュー">
          {navigationItems.map((item) => (
            <NavItem
              key={item.page}
              item={item}
              active={page === item.page}
              householdId={navigationHouseholdId}
            />
          ))}
        </nav>
      )}
      <div className="sidebar-bottom">{profile}</div>
    </>
  );

  const hasPurchaseHeader = page === "new" || page === "draft";
  const currentPageTitle = activeHousehold || hasPurchaseHeader ? pageTitle(page) : "家計簿";
  const barContext =
    page === "home" ? currentPageTitle : (activeHousehold?.name ?? currentPageTitle);

  return (
    <div className="app-shell">
      <a className="skip-link" href="#main-content">
        メインコンテンツへ移動
      </a>
      {isMobileViewport !== true && (
        <aside className="sidebar desktop-sidebar">{sidebarContent}</aside>
      )}
      <main
        className="main-area"
        id="main-content"
        ref={mainContentRef}
        tabIndex={-1}
        data-purchase-header={hasPurchaseHeader || undefined}
      >
        <header className="topbar">
          {hasPurchaseHeader && (
            <button
              className="icon-button topbar-purchase-back"
              type="button"
              aria-label="戻る"
              onClick={onBackFromPurchase}
            >
              <ChevronLeft size={20} aria-hidden />
            </button>
          )}
          <div className="crumb">
            <b className="topbar-desktop-context" title={barContext}>
              {barContext}
            </b>
            {hasPurchaseHeader ? (
              <h1 className="topbar-purchase-title">{currentPageTitle}</h1>
            ) : (
              <b className="topbar-mobile-context" title={barContext}>
                {barContext}
              </b>
            )}
          </div>
          <div className="topbar-actions">
            {syncLabel &&
              (householdId && activeHousehold ? (
                <Link
                  className={`sync-status-pill ${failedOutboxCount ? "sync-status-error" : ""}`}
                  to="/households/$householdId/new"
                  params={{ householdId }}
                  hash={hasOutboxEntries ? "purchase-outbox" : undefined}
                  onClick={onNavigateToPurchase}
                  aria-label={
                    hasOutboxEntries ? `${syncLabel}。送信一覧を開く` : `${syncLabel}。買い物を追加`
                  }
                >
                  {syncPillContent}
                </Link>
              ) : (
                <span
                  className={`sync-status-pill ${failedOutboxCount ? "sync-status-error" : ""}`}
                  aria-label={syncLabel}
                >
                  {syncPillContent}
                </span>
              ))}
          </div>
        </header>
        {outbox.reloadMessage && (
          <div className="database-upgrade-notice" role="alert">
            <span>{outbox.reloadMessage}</span>
            <button type="button" onClick={() => window.location.reload()}>
              再読み込み
            </button>
          </div>
        )}
        {pendingInvitation && (
          <section className="invitation-prompt" aria-label="家計簿への招待">
            <strong>家計簿への招待</strong>
            <button
              className="button button-primary"
              type="button"
              aria-disabled={acceptingInvitation}
              onClick={() => void acceptInvitation()}
            >
              {acceptingInvitation ? "参加中…" : "参加する"}
            </button>
            <button
              className="icon-button invitation-dismiss"
              type="button"
              aria-label="閉じる"
              disabled={acceptingInvitation}
              onClick={() => {
                dismissPendingInvitation();
                focusMainContent();
              }}
            >
              <X size={18} aria-hidden="true" />
            </button>
          </section>
        )}
        <div className="page-content" key={householdId ?? "no-household"}>
          <householdRouteContext.Provider value={routeContext}>
            <GraphQLErrorBoundary key={pathname}>
              <Suspense fallback={<LoadingState label={`${pageTitle(page)}を読み込んでいます`} />}>
                {householdLoading || reopeningHousehold ? (
                  <LoadingState label="家計簿を開いています" />
                ) : householdLoadError ? (
                  <section className="welcome-panel" role="alert">
                    <h1>家計簿を開けませんでした</h1>
                    <p>{householdLoadError}</p>
                    <button
                      className="button button-primary"
                      type="button"
                      onClick={retryHousehold}
                    >
                      再試行 <ChevronRight size={18} />
                    </button>
                  </section>
                ) : activeHousehold ? (
                  <Outlet />
                ) : (
                  <HouseholdSelection
                    households={households}
                    unavailable={householdUnavailable}
                    onSelect={selectHousehold}
                    onCreate={(name) => createHousehold({ name, memberNames: [] })}
                    onCreated={(created) => {
                      addHouseholdToMenu(created);
                      setHouseholdMenu(false);
                      navigateToHouseholdPage(created.id, "home", true);
                    }}
                  />
                )}
              </Suspense>
            </GraphQLErrorBoundary>
          </householdRouteContext.Provider>
        </div>
      </main>
      {notice && <Notice message={notice.message} kind={notice.kind} />}
      {isMobileViewport === true && (
        <nav className="mobile-dock" aria-label="主な画面">
          {activeHousehold &&
            householdId &&
            dockItems.map((item) => {
              const { icon: Icon, label, to } = item;
              const active = page === item.page;
              return (
                <Link
                  key={item.page}
                  className={active ? "dock-active" : undefined}
                  aria-current={active ? "page" : undefined}
                  to={to}
                  params={{ householdId }}
                  activeOptions={{ exact: true }}
                >
                  <Icon aria-hidden="true" />
                  <span>{label}</span>
                </Link>
              );
            })}
          <MobileMore
            key={pathname}
            householdId={activeHousehold?.id}
            page={page}
            displayName={viewer.displayName}
            loggingOut={loggingOut}
            logout={logout}
          />
        </nav>
      )}
      <Dialog.Root
        open={createOpen}
        onOpenChange={(open) => {
          if (!open && !createHouseholdInFlight.current) closeCreateHousehold();
        }}
      >
        <Dialog.Portal>
          <Dialog.Backdrop className="dialog-backdrop" />
          <Dialog.Popup
            className="dialog-popup"
            initialFocus={newHouseholdNameRef}
            finalFocus={() =>
              createHouseholdCompleted.current ? false : householdSwitchRef.current
            }
          >
            <div className="dialog-header">
              <Dialog.Title>家計簿を追加</Dialog.Title>
              <Dialog.Close
                className="icon-button"
                render={<button type="button" aria-label="閉じる" disabled={creatingHousehold} />}
              >
                <X size={18} aria-hidden="true" />
              </Dialog.Close>
            </div>
            <form
              className="dialog-form"
              onSubmit={(event) => {
                event.preventDefault();
                void createFromMenu();
              }}
            >
              <div className="field-group">
                <label htmlFor="new-household-name">家計簿名</label>
                <input
                  id="new-household-name"
                  ref={newHouseholdNameRef}
                  aria-invalid={invalidHouseholdName}
                  aria-describedby={invalidHouseholdName ? "new-household-name-error" : undefined}
                  value={newHouseholdName}
                  onChange={(event) => {
                    setNewHouseholdName(event.currentTarget.value);
                    setCreateError("");
                  }}
                  placeholder="例: ふたり暮らし、実家"
                  required
                  disabled={creatingHousehold}
                />
                {invalidHouseholdName && (
                  <small id="new-household-name-error">家計簿名が長すぎます</small>
                )}
              </div>
              {createError && (
                <p className="inline-error" role="alert">
                  <span>!</span>
                  {createError}
                </p>
              )}
              <div className="dialog-actions">
                <button
                  className="button button-outline"
                  type="button"
                  disabled={creatingHousehold}
                  onClick={closeCreateHousehold}
                >
                  キャンセル
                </button>
                <button
                  className="button button-primary"
                  type="submit"
                  disabled={creatingHousehold || !isValidHouseholdName(newHouseholdName)}
                >
                  {creatingHousehold ? "作成中…" : "作成する"}
                </button>
              </div>
            </form>
          </Dialog.Popup>
        </Dialog.Portal>
      </Dialog.Root>
    </div>
  );
}

function MobileMore({
  householdId,
  page,
  displayName,
  loggingOut,
  logout,
}: {
  householdId: string | undefined;
  page: AppPage;
  displayName: string;
  loggingOut: boolean;
  logout: () => Promise<void>;
}) {
  const [open, setOpen] = useState(false);
  return (
    <Popover.Root open={open} onOpenChange={setOpen}>
      <Popover.Trigger
        className={`mobile-more-trigger${isMobileMenuPage(page) ? " dock-active" : ""}`}
        aria-current={isMobileMenuPage(page) ? "true" : undefined}
      >
        <Ellipsis aria-hidden="true" />
        <span>その他</span>
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Positioner
          className="mobile-more-positioner"
          positionMethod="fixed"
          side="top"
          align="end"
          sideOffset={12}
          collisionPadding={12}
        >
          <Popover.Popup className="mobile-more-popup" aria-label="その他">
            {householdId && (
              <nav className="main-nav" aria-label="その他の画面">
                {mobileMenuItems.map((item) => (
                  <NavItem
                    key={item.page}
                    item={item}
                    active={page === item.page}
                    householdId={householdId}
                    onClick={page === item.page ? () => setOpen(false) : undefined}
                  />
                ))}
              </nav>
            )}
            <div className="mobile-more-account">
              <span className="mobile-more-name">{displayName}</span>
              <button
                className="nav-item"
                type="button"
                disabled={loggingOut}
                onClick={() => void logout()}
              >
                <LogOut aria-hidden="true" />
                <span>{loggingOut ? "ログアウト中…" : "ログアウト"}</span>
              </button>
            </div>
          </Popover.Popup>
        </Popover.Positioner>
      </Popover.Portal>
    </Popover.Root>
  );
}

function NavItem({
  item,
  active,
  householdId,
  onClick,
}: {
  item: NavigationItem;
  active: boolean;
  householdId: string;
  onClick?: () => void;
}) {
  const { label, icon: Icon, to } = item;
  const content = (
    <>
      <Icon aria-hidden="true" />
      <span>{label}</span>
    </>
  );
  return (
    <Link
      className={active ? "nav-item nav-active" : "nav-item"}
      to={to}
      params={{ householdId }}
      activeOptions={{ exact: true }}
      aria-current={active ? "page" : undefined}
      onClick={onClick}
    >
      {content}
    </Link>
  );
}

function pageTitle(page: AppPage) {
  if (page === "new") return "買い物を追加";
  if (page === "draft") return "共有下書き";
  return navigationItems.find((item) => item.page === page)?.label ?? "家計簿";
}
