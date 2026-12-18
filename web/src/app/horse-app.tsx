import { Dialog } from "@base-ui/react/dialog";
import { useConfirm } from "../shared/ui";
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
  type ReactNode,
} from "react";

import type { AppPage } from "./app-page";

import { createHousehold, isValidHouseholdName } from "../entities/household";
import { useCreateAndPostPurchase } from "../entities/purchase";
import { HorseSignIn, HouseholdSelection } from "../pages/access";
import { errorMessage, usePurchaseOutbox } from "../shared/lib";
import { Notice, type NoticeKind } from "../shared/ui";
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
    householdLoading,
    householdLoadError,
    loading,
    error,
    refreshHousehold,
    updateHouseholdName,
    leaveHouseholdSession,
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
  const householdMenuOpen = householdMenu;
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
    clearOfflineDraftScope();
    if (hadUnsavedChanges) unsavedChangesRegistry.clearAll();
    setLoggingOut(true);
    try {
      const response = await fetch("/auth/logout", {
        method: "POST",
        credentials: "include",
      });
      if (!response.ok) throw new Error("ログアウトできませんでした");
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
  if (error || !viewer)
    return (
      <HorseSignIn
        loginHref={`/auth/login?returnTo=${encodeURIComponent(returnTo)}`}
        pendingInvitation={pendingInvitation}
        error={error === "ログインして家計簿を開く" ? "" : error}
      />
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
        {isMobileViewport && (
          <Dialog.Close
            className="icon-button close-menu"
            render={<button type="button" aria-label="メニューを閉じる" />}
          >
            <X size={19} aria-hidden="true" />
          </Dialog.Close>
        )}
      </div>
      {activeHousehold && (
        <MenuPrimitive.Root open={householdMenuOpen} onOpenChange={setHouseholdMenu}>
          <MenuPrimitive.Trigger className="household-switch" ref={householdSwitchRef}>
            <span className="household-name">
              <b>{activeHousehold.name}</b>
            </span>
            <ChevronDown size={15} aria-hidden="true" />
          </MenuPrimitive.Trigger>
          <MenuPrimitive.Portal>
            <MenuPrimitive.Positioner className="floating-positioner" sideOffset={4}>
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
      )}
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
        <NavItem
          icon={<Home aria-hidden="true" />}
          label="ホーム"
          active={page === "home"}
          to="/households/$householdId"
          householdId={householdId ?? ""}
        />
        <NavItem
          icon={<BookOpen aria-hidden="true" />}
          label="帳簿"
          active={page === "ledger"}
          to="/households/$householdId/ledger"
          householdId={householdId ?? ""}
        />
        <NavItem
          icon={<BarChart3 aria-hidden="true" />}
          label="支出内訳"
          active={page === "analysis"}
          to="/households/$householdId/analysis"
          householdId={householdId ?? ""}
        />
        <NavItem
          icon={<ArrowLeftRight aria-hidden="true" />}
          label="精算"
          active={page === "settlement"}
          to="/households/$householdId/settlement"
          householdId={householdId ?? ""}
        />
        <NavItem
          icon={<FileImage aria-hidden="true" />}
          label="証憑"
          active={page === "imports"}
          to="/households/$householdId/imports"
          householdId={householdId ?? ""}
        />
      </nav>
      <div className="sidebar-bottom">
        <NavItem
          icon={<Settings2 aria-hidden="true" />}
          label="設定"
          active={page === "settings"}
          to="/households/$householdId/settings"
          householdId={householdId ?? ""}
        />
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
      </div>
    </>
  );

  return (
    <Dialog.Root
      open={isMobileViewport === true && mobileMenu}
      onOpenChange={(open, details) => {
        setMobileMenuPathname(open ? pathname : null);
        if (open) setHouseholdMenu(details.trigger?.id === "mobile-household-switch");
      }}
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
              aria-label="メインメニュー"
              initialFocus={householdMenuOpen ? householdSwitchRef : undefined}
              finalFocus={mobileMenuPathname && mobileMenuPathname !== pathname ? false : undefined}
            >
              {sidebarContent}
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
            <div className="crumb">
              <b>{pageTitle(page)}</b>
            </div>
            <div className="topbar-actions">
              {activeHousehold && (
                <Dialog.Trigger className="mobile-household-chip" id="mobile-household-switch">
                  <span>{activeHousehold.name}</span>
                  <ChevronDown size={13} aria-hidden="true" />
                </Dialog.Trigger>
              )}
              {syncLabel && (
                <Link
                  className={`sync-status-pill ${failedOutboxCount ? "sync-status-error" : ""}`}
                  to="/households/$householdId/new"
                  params={{ householdId: householdId ?? "" }}
                  onClick={(event) => {
                    if (!household) {
                      event.preventDefault();
                      return;
                    }
                    onNavigateToPurchase();
                  }}
                  aria-disabled={!household}
                  tabIndex={household ? undefined : -1}
                >
                  {!outbox.online ? (
                    <WifiOff size={15} />
                  ) : failedOutboxCount ? (
                    <AlertCircle size={15} />
                  ) : (
                    <CloudUpload size={15} />
                  )}
                  <span>{syncLabel}</span>
                </Link>
              )}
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
                  fallback={<div className="loading-screen">購入履歴を読み込んでいます</div>}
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
        {householdId && (
        <nav className="mobile-dock" aria-label="モバイルメニュー">
          <Link
            className={page === "home" ? "dock-active" : ""}
            aria-current={page === "home" ? "page" : undefined}
            to="/households/$householdId"
            params={{ householdId: householdId ?? "" }}
          >
            <Home aria-hidden="true" />
            <span>ホーム</span>
          </Link>
          <Link
            className={page === "ledger" ? "dock-active" : ""}
            aria-current={page === "ledger" ? "page" : undefined}
            to="/households/$householdId/ledger"
            params={{ householdId: householdId ?? "" }}
          >
            <BookOpen aria-hidden="true" />
            <span>帳簿</span>
          </Link>
          <Link
            className={page === "new" ? "dock-add dock-active" : "dock-add"}
            aria-current={page === "new" ? "page" : undefined}
            to="/households/$householdId/new"
            params={{ householdId: householdId ?? "" }}
            onClick={() => {
              onNavigateToPurchase();
            }}
          >
            <Plus aria-hidden="true" />
            <span>追加</span>
          </Link>
          <Link
            className={page === "settlement" ? "dock-active" : ""}
            aria-current={page === "settlement" ? "page" : undefined}
            to="/households/$householdId/settlement"
            params={{ householdId: householdId ?? "" }}
          >
            <ArrowLeftRight aria-hidden="true" />
            <span>精算</span>
          </Link>
          <Link
            className={page === "settings" ? "dock-active" : ""}
            aria-current={page === "settings" ? "page" : undefined}
            to="/households/$householdId/settings"
            params={{ householdId: householdId ?? "" }}
          >
            <Settings2 aria-hidden="true" />
            <span>設定</span>
          </Link>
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
  icon,
  label,
  active,
  to,
  householdId,
}: {
  icon: ReactNode;
  label: string;
  active: boolean;
  to:
    | "/households/$householdId"
    | "/households/$householdId/ledger"
    | "/households/$householdId/analysis"
    | "/households/$householdId/settlement"
    | "/households/$householdId/imports"
    | "/households/$householdId/settings";
  householdId: string;
}) {
  // 世帯が未確定のまま遷移すると /households//ledger のような壊れたURLになるため、リンクにしない。
  if (!householdId) {
    return (
      <span className="nav-item" aria-disabled="true">
        {icon}
        <span>{label}</span>
      </span>
    );
  }
  return (
    <Link
      className={`nav-item ${active ? "nav-active" : ""}`}
      to={to}
      params={{ householdId }}
      aria-current={active ? "page" : undefined}
    >
      {icon}
      <span>{label}</span>
    </Link>
  );
}

function pageTitle(page: AppPage) {
  return (
    {
      home: "ホーム",
      ledger: "帳簿",
      new: "買い物を追加",
      draft: "共有下書き",
      settlement: "精算",
      analysis: "支出内訳",
      imports: "証憑",
      settings: "設定",
    } as Record<AppPage, string>
  )[page];
}
