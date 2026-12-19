import { Dialog } from "@base-ui/react/dialog";
import { Menu as MenuPrimitive } from "@base-ui/react/menu";
import { Link, Outlet, useNavigate, useRouterState } from "@tanstack/react-router";
import {
  ArrowLeftRight,
  AlertCircle,
  BarChart3,
  BookOpen,
  Check,
  CloudUpload,
  ChevronDown,
  ChevronRight,
  FileImage,
  Home,
  LogOut,
  Menu,
  Plus,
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

import type { AppPage } from "./app-page";

import { createHousehold, isValidHouseholdName } from "../entities/household";
import { useCreateAndPostPurchase } from "../entities/purchase";
import { HorseSignIn, HouseholdSelection } from "../pages/access";
import { errorMessage, usePurchaseOutbox } from "../shared/lib";
import { LoadingState, Notice, useConfirm, type NoticeKind } from "../shared/ui";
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

export { shouldAutoNavigateAfterPurchase };

const navigationItems = {
  home: { label: "ホーム", icon: Home, to: "/households/$householdId", surface: "dock" },
  ledger: { label: "帳簿", icon: BookOpen, to: "/households/$householdId/ledger", surface: "dock" },
  new: { label: "追加", icon: Plus, to: "/households/$householdId/new", surface: "dock" },
  analysis: {
    label: "支出内訳",
    icon: BarChart3,
    to: "/households/$householdId/analysis",
    surface: "drawer",
  },
  settlement: {
    label: "精算",
    icon: ArrowLeftRight,
    to: "/households/$householdId/settlement",
    surface: "dock",
  },
  imports: {
    label: "証憑",
    icon: FileImage,
    to: "/households/$householdId/imports",
    surface: "drawer",
  },
  settings: {
    label: "設定",
    icon: Settings2,
    to: "/households/$householdId/settings",
    surface: "dock",
  },
} as const;

type NavigationPage = keyof typeof navigationItems;

function isNavigationPage(page: string): page is NavigationPage {
  return Object.hasOwn(navigationItems, page);
}

const navigationPages = Object.keys(navigationItems).filter(isNavigationPage);
const sidebarPages = navigationPages.filter((page) => page !== "new" && page !== "settings");
const drawerPages = navigationPages.filter((page) => navigationItems[page].surface === "drawer");
const dockPages = navigationPages.filter((page) => navigationItems[page].surface === "dock");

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

export function App() {
  const navigate = useNavigate();
  const returnTo = useRouterState({
    select: (state) => `${state.location.pathname}${state.location.searchStr}`,
  });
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
  const [mobileMenuPathname, setMobileMenuPathname] = useState<string | null>(null);
  const mobileMenu = mobileMenuPathname === pathname;
  const isMobileViewport = useSyncExternalStore(
    subscribeToMobileViewport,
    getMobileViewport,
    getServerMobileViewport,
  );
  const [householdMenu, setHouseholdMenu] = useState(false);
  const [createOpen, setCreateOpen] = useState(false);
  const [newHouseholdName, setNewHouseholdName] = useState("");
  const [newMemberNames, setNewMemberNames] = useState("");
  const [creatingHousehold, setCreatingHousehold] = useState(false);
  const [createError, setCreateError] = useState("");
  const createHouseholdInFlight = useRef(false);
  const createHouseholdCompleted = useRef(false);
  const householdSwitchRef = useRef<HTMLButtonElement>(null);
  const newHouseholdNameRef = useRef<HTMLInputElement>(null);
  const parsedMemberNames = newMemberNames
    .split(/[,、\n]/)
    .map((name) => name.trim())
    .filter(Boolean);
  const invalidHouseholdName = !!newHouseholdName.trim() && !isValidHouseholdName(newHouseholdName);
  const invalidMemberNames =
    parsedMemberNames.length > 12 || parsedMemberNames.some((name) => !isValidHouseholdName(name));
  const [notice, setNotice] = useState<{ message: string; kind: NoticeKind } | null>(null);
  const noticeTimeout = useRef<number | undefined>(undefined);
  const [loggingOut, setLoggingOut] = useState(false);
  const appShellRef = useRef<HTMLDivElement>(null);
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
  useEffect(() => {
    if (redirectHouseholdId) navigateToHouseholdPage(redirectHouseholdId, "home", true);
  }, [redirectHouseholdId, navigateToHouseholdPage]);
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
      window.localStorage,
      activeHousehold.accounts.filter(({ poolId }) => Boolean(poolId)),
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
  const syncLabel = !outbox.online
    ? "オフライン"
    : failedOutboxCount > 0
      ? `送信失敗 ${failedOutboxCount}件`
      : pendingOutboxCount > 0
        ? `送信待ち ${pendingOutboxCount}件`
        : "";
  const SyncIcon = !outbox.online ? WifiOff : failedOutboxCount > 0 ? AlertCircle : CloudUpload;
  const syncPillContent = (
    <>
      <SyncIcon size={16} aria-hidden="true" />
      <span>{syncLabel}</span>
    </>
  );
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
    setNewMemberNames("");
  };
  const createFromMenu = async () => {
    const name = newHouseholdName.trim();
    if (createHouseholdInFlight.current || !isValidHouseholdName(name) || invalidMemberNames)
      return;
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
      const created = await createHousehold({ name, memberNames: parsedMemberNames });
      addHouseholdToMenu(created);
      createHouseholdCompleted.current = true;
      closeCreateHousehold();
      setMobileMenuPathname(null);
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
  const routeContext = useMemo(
    () => ({
      household: activeHousehold,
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
        <div className="brand-mark">h</div>
        <span className="loading-dot" /> 家計簿を開いています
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
  if (!viewer)
    return (
      <HorseSignIn
        loginHref={`/auth/login?returnTo=${encodeURIComponent(returnTo)}`}
        pendingInvitation={pendingInvitation}
      />
    );

  const renderHouseholdMenu = (className: string) =>
    activeHousehold && (
      <MenuPrimitive.Root open={householdMenu} onOpenChange={setHouseholdMenu}>
        <MenuPrimitive.Trigger className={className} ref={householdSwitchRef}>
          <span className="household-name">{activeHousehold.name}</span>
          <ChevronDown size={15} aria-hidden="true" />
        </MenuPrimitive.Trigger>
        <MenuPrimitive.Portal>
          <MenuPrimitive.Positioner
            className="floating-positioner"
            align={isMobileViewport ? "end" : "start"}
            sideOffset={6}
          >
            <MenuPrimitive.Popup className="household-menu">
              {households.map((item) => (
                <MenuPrimitive.Item
                  key={item.id}
                  className="household-option"
                  aria-current={item.id === activeHousehold.id ? "true" : undefined}
                  onClick={() => selectHousehold(item.id)}
                >
                  <span className="household-menu-label">{item.name}</span>
                  {item.id === activeHousehold.id && <Check size={14} aria-hidden="true" />}
                </MenuPrimitive.Item>
              ))}
              <MenuPrimitive.Separator className="household-menu-divider" />
              <MenuPrimitive.Item
                className="household-menu-create"
                onClick={() => {
                  createHouseholdCompleted.current = false;
                  setCreateOpen(true);
                }}
              >
                <Plus size={15} aria-hidden="true" />
                <span>家計簿を追加</span>
              </MenuPrimitive.Item>
            </MenuPrimitive.Popup>
          </MenuPrimitive.Positioner>
        </MenuPrimitive.Portal>
      </MenuPrimitive.Root>
    );
  const profile = (
    <div className="profile-row">
      <div>
        <b>{viewer.displayName}</b>
      </div>
      <button
        className="icon-button"
        type="button"
        aria-label="ログアウト"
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
        {householdId ? (
          <Link className="brand" to="/households/$householdId" params={{ householdId }}>
            <span className="brand-mark">h</span>
            <span>Horse</span>
          </Link>
        ) : (
          <span className="brand">
            <span className="brand-mark">h</span>
            <span>Horse</span>
          </span>
        )}
      </div>
      {renderHouseholdMenu("household-switch")}
      {activeHousehold && (
        <Link
          className="button button-primary sidebar-cta"
          to="/households/$householdId/new"
          params={{ householdId: activeHousehold.id }}
          onClick={onNavigateToPurchase}
        >
          <Plus size={17} aria-hidden="true" /> 買い物を追加
        </Link>
      )}
      <nav className="main-nav" aria-label="メニュー">
        {sidebarPages.map((item) => (
          <NavItem key={item} item={item} active={page === item} householdId={householdId} />
        ))}
      </nav>
      <div className="sidebar-bottom">
        <NavItem item="settings" active={page === "settings"} householdId={householdId} />
        {profile}
      </div>
    </>
  );

  return (
    <Dialog.Root
      open={isMobileViewport === true && mobileMenu}
      onOpenChange={(open) => setMobileMenuPathname(open ? pathname : null)}
    >
      <div className="app-shell" ref={appShellRef}>
        <a className="skip-link" href="#main-content">
          メインコンテンツへ移動
        </a>
        {isMobileViewport === true ? (
          <Dialog.Portal container={appShellRef}>
            <Dialog.Backdrop className="sidebar-scrim" />
            <Dialog.Popup
              className="sidebar"
              id="primary-navigation"
              finalFocus={mobileMenuPathname && mobileMenuPathname !== pathname ? false : undefined}
            >
              <div className="sidebar-top">
                <Dialog.Title className="drawer-title">その他</Dialog.Title>
                <Dialog.Close
                  className="icon-button close-menu"
                  render={<button type="button" aria-label="メニューを閉じる" />}
                >
                  <X size={19} aria-hidden="true" />
                </Dialog.Close>
              </div>
              <nav className="main-nav" aria-label="その他のページ">
                {drawerPages.map((item) => (
                  <NavItem
                    key={item}
                    item={item}
                    active={page === item}
                    householdId={householdId}
                    onCurrentClick={() => setMobileMenuPathname(null)}
                  />
                ))}
              </nav>
              <div className="sidebar-bottom">{profile}</div>
            </Dialog.Popup>
          </Dialog.Portal>
        ) : (
          <aside className="sidebar desktop-sidebar">{sidebarContent}</aside>
        )}
        <main className="main-area" id="main-content" ref={mainContentRef} tabIndex={-1}>
          <header className="topbar">
            <Dialog.Trigger
              className="icon-button menu-toggle"
              render={<button type="button" aria-label="メニューを開く" />}
            >
              <Menu size={20} aria-hidden="true" />
            </Dialog.Trigger>
            <div className="crumb" aria-hidden={isMobileViewport === true && page === "settings"}>
              <b>{pageTitle(page)}</b>
            </div>
            <div className="topbar-actions">
              {isMobileViewport === true && renderHouseholdMenu("mobile-household-chip")}
              {syncLabel &&
                (householdId && household ? (
                  <Link
                    className={`sync-status-pill ${failedOutboxCount ? "sync-status-error" : ""}`}
                    to="/households/$householdId/new"
                    params={{ householdId }}
                    onClick={onNavigateToPurchase}
                    aria-label={syncLabel}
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
              <p>家計簿への招待が届いています。参加しますか？</p>
              <button
                className="button button-primary"
                type="button"
                disabled={acceptingInvitation}
                onClick={() => void acceptInvitation()}
              >
                {acceptingInvitation ? "参加中" : "招待を受け入れる"}
              </button>
              <button className="text-button" type="button" onClick={dismissPendingInvitation}>
                閉じる
              </button>
            </section>
          )}
          <div className="page-content" key={householdId ?? "no-household"}>
            <householdRouteContext.Provider value={routeContext}>
              <GraphQLErrorBoundary key={pathname}>
                <Suspense
                  fallback={<LoadingState label={`${pageTitle(page)}を読み込んでいます`} />}
                >
                  {householdLoading ? (
                    <div className="loading-screen">
                      <span className="loading-dot" /> 家計簿を開いています
                    </div>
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
        {activeHousehold && householdId && (
          <nav
            className="mobile-dock"
            aria-label="モバイルメニュー"
            hidden={isMobileViewport === true && mobileMenu}
          >
            {dockPages.map((item) => {
              const { icon: Icon, label, to } = navigationItems[item];
              const active = page === item;
              return (
                <Link
                  key={item}
                  className={[item === "new" && "dock-add", active && "dock-active"]
                    .filter(Boolean)
                    .join(" ")}
                  aria-current={active ? "page" : undefined}
                  to={to}
                  params={{ householdId }}
                  onClick={item === "new" ? onNavigateToPurchase : undefined}
                >
                  <Icon aria-hidden="true" />
                  <span>{label}</span>
                </Link>
              );
            })}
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
                <div className="field-group">
                  <label htmlFor="new-household-members">一緒に使うメンバー名（任意）</label>
                  <input
                    id="new-household-members"
                    aria-invalid={invalidMemberNames}
                    aria-describedby={
                      invalidMemberNames ? "new-household-members-error" : undefined
                    }
                    value={newMemberNames}
                    onChange={(event) => {
                      setNewMemberNames(event.currentTarget.value);
                      setCreateError("");
                    }}
                    placeholder="例: パートナー（カンマ区切りで複数可）"
                    disabled={creatingHousehold}
                  />
                </div>
                {invalidMemberNames && (
                  <small id="new-household-members-error">
                    {parsedMemberNames.length > 12
                      ? "メンバーは12人までです"
                      : "長すぎるメンバー名があります"}
                  </small>
                )}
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
                    disabled={
                      creatingHousehold ||
                      !isValidHouseholdName(newHouseholdName) ||
                      invalidMemberNames
                    }
                  >
                    {creatingHousehold ? "作成中…" : "作成する"}
                  </button>
                </div>
              </form>
            </Dialog.Popup>
          </Dialog.Portal>
        </Dialog.Root>
      </div>
    </Dialog.Root>
  );
}

function NavItem({
  item,
  active,
  householdId,
  onCurrentClick,
}: {
  item: NavigationPage;
  active: boolean;
  householdId: string | undefined;
  onCurrentClick?: () => void;
}) {
  const { label, icon: Icon, to } = navigationItems[item];
  const content = (
    <>
      <Icon aria-hidden="true" />
      <span>{label}</span>
    </>
  );
  if (!householdId) {
    return (
      <span className="nav-item" aria-disabled="true">
        {content}
      </span>
    );
  }
  return (
    <Link
      className={active ? "nav-item nav-active" : "nav-item"}
      to={to}
      params={{ householdId }}
      aria-current={active ? "page" : undefined}
      onClick={active ? onCurrentClick : undefined}
    >
      {content}
    </Link>
  );
}

function pageTitle(page: AppPage) {
  if (page === "new") return "買い物を追加";
  if (page === "draft") return "共有下書き";
  return navigationItems[page].label;
}
