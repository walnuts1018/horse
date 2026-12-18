import { Dialog } from "@base-ui/react/dialog";
import { Link, Outlet, useRouterState } from "@tanstack/react-router";
import {
  ArrowLeftRight,
  AlertCircle,
  BookOpen,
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
  type SubmitEvent,
} from "react";

import type { AppPage } from "./app-page";

import { createHousehold } from "../entities/household";
import { useCreateAndPostPurchase } from "../entities/purchase";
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

const mobileViewportQuery = "(width <= 760px)";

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
  const householdMenuOpen = householdMenu && households.length > 1;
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
    writeOfflineDraftScope(viewer.id, activeHousehold.id);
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
      if (unsaved && getCurrentPage() === "new") clearAutoNavigate();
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
  const logout = async () => {
    const dirtyIds = unsavedChangesRegistry.getDirtyIds();
    const hadUnsavedChanges = dirtyIds.length > 0;
    if (hadUnsavedChanges && !window.confirm("未保存の変更を破棄してログアウトしますか？")) return;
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
      showNotice,
    ],
  );

  if (loading)
    return (
      <main className="loading-screen">
        <div className="brand-mark">h</div>
        <span className="loading-dot" /> 家計簿を開いています
      </main>
    );
  if (error || !viewer)
    return (
      <main className="auth-screen">
        <div className="auth-card">
          <div className="brand-mark">h</div>
          <h1>家計簿</h1>
          <a
            className="button button-primary button-wide"
            href={`/auth/login?returnTo=${encodeURIComponent(returnTo)}`}
          >
            ログイン <ChevronRight size={18} />
          </a>
          {pendingInvitation && <p>ログイン後に招待を確認できます</p>}
          {error && error !== "ログインして家計簿を開く" && (
            <p className="inline-error" role="alert">
              {error}
            </p>
          )}
        </div>
      </main>
    );

  return (
    <Dialog.Root
      open={isMobileViewport === false || (isMobileViewport === true && mobileMenu)}
      modal={isMobileViewport === true}
      onOpenChange={(open) => setMobileMenuPathname(open ? pathname : null)}
    >
      <div className="app-shell" ref={appShellRef}>
        <a className="skip-link" href="#main-content">
          メインコンテンツへ移動
        </a>
        <Dialog.Portal container={appShellRef}>
          <Dialog.Backdrop className="sidebar-scrim" />
          <Dialog.Popup
            className={`sidebar ${mobileMenu ? "sidebar-open" : ""}`}
            id="primary-navigation"
            aria-label="メインメニュー"
            initialFocus={isMobileViewport === true}
            render={<aside />}
          >
            <div className="sidebar-top">
              <Link
                className="brand"
                to="/households/$householdId"
                params={{ householdId: householdId ?? "" }}
              >
                <span className="brand-mark">h</span>
                <span>Horse</span>
              </Link>
              <Dialog.Close
                className="icon-button close-menu"
                render={<button type="button" aria-label="メニューを閉じる" />}
              >
                <X size={19} />
              </Dialog.Close>
            </div>
            {households.length > 1 ? (
              <button
                className="household-switch"
                type="button"
                onClick={() => setHouseholdMenu((open) => !open)}
                aria-expanded={householdMenuOpen}
                aria-controls="household-menu"
              >
                <span className="household-name">
                  <b>{activeHousehold?.name ?? "家計簿"}</b>
                </span>
                <ChevronDown size={15} aria-hidden="true" />
              </button>
            ) : (
              <div className="household-static">
                <b>{activeHousehold?.name ?? "家計簿"}</b>
              </div>
            )}
            {householdMenuOpen && (
              <div className="household-menu" id="household-menu">
                {households.map((item) => (
                  <button
                    key={item.id}
                    type="button"
                    onClick={() => {
                      selectHousehold(item.id);
                      setHouseholdMenu(false);
                    }}
                  >
                    {item.name}
                  </button>
                ))}
              </div>
            )}
            <nav className="main-nav" aria-label="メニュー">
              <NavItem
                icon={<Home />}
                label="ホーム"
                active={page === "home"}
                to="/households/$householdId"
                householdId={householdId ?? ""}
              />
              <NavItem
                icon={<BookOpen />}
                label="帳簿"
                active={page === "ledger"}
                to="/households/$householdId/ledger"
                householdId={householdId ?? ""}
              />
              <NavItem
                icon={<ArrowLeftRight />}
                label="精算"
                active={page === "settlement"}
                to="/households/$householdId/settlement"
                householdId={householdId ?? ""}
              />
              <NavItem
                icon={<FileImage />}
                label="証憑"
                active={page === "imports"}
                to="/households/$householdId/imports"
                householdId={householdId ?? ""}
              />
            </nav>
            <div className="sidebar-bottom">
              <NavItem
                icon={<Settings2 />}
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
                  <LogOut size={16} />
                </button>
              </div>
            </div>
          </Dialog.Popup>
        </Dialog.Portal>
        <main className="main-area" id="main-content" ref={mainContentRef} tabIndex={-1}>
          <header className="topbar">
            <Dialog.Trigger
              className="icon-button menu-toggle"
              aria-expanded={mobileMenu}
              aria-controls="primary-navigation"
              render={<button type="button" aria-label="メニューを開く" />}
            >
              <Menu size={20} />
            </Dialog.Trigger>
            <div className="crumb">
              <b>{pageTitle(page)}</b>
            </div>
            <div className="topbar-actions">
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
              <GraphQLErrorBoundary key={returnTo}>
                <Suspense
                  fallback={<div className="loading-screen">購入履歴を読み込んでいます</div>}
                >
                  {householdLoading ? (
                    <div className="loading-screen">
                      <span className="loading-dot" /> 家計簿を開いています
                    </div>
                  ) : householdLoadError ? (
                    <section className="welcome-panel" role="alert">
                      <span className="eyebrow">読み込みエラー</span>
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
                    <EmptyHousehold
                      households={households}
                      onSelect={selectHousehold}
                      onCreated={(id) => {
                        void refreshHousehold(id);
                        setHouseholdMenu(false);
                        setHouseholds((items) => [{ id, name: "家計簿" }, ...items]);
                      }}
                    />
                  )}
                </Suspense>
              </GraphQLErrorBoundary>
            </householdRouteContext.Provider>
          </div>
        </main>
        {notice && <Notice message={notice.message} kind={notice.kind} />}
        <nav className="mobile-dock" aria-label="モバイルメニュー">
          <Link
            className={page === "home" ? "dock-active" : ""}
            aria-current={page === "home" ? "page" : undefined}
            to="/households/$householdId"
            params={{ householdId: householdId ?? "" }}
          >
            <Home />
            <span>ホーム</span>
          </Link>
          <Link
            className={page === "ledger" ? "dock-active" : ""}
            aria-current={page === "ledger" ? "page" : undefined}
            to="/households/$householdId/ledger"
            params={{ householdId: householdId ?? "" }}
          >
            <BookOpen />
            <span>帳簿</span>
          </Link>
          <Link
            className="dock-add"
            to="/households/$householdId/new"
            params={{ householdId: householdId ?? "" }}
            onClick={() => {
              onNavigateToPurchase();
            }}
          >
            <Plus />
            <span>追加</span>
          </Link>
          <Link
            className={page === "settlement" ? "dock-active" : ""}
            aria-current={page === "settlement" ? "page" : undefined}
            to="/households/$householdId/settlement"
            params={{ householdId: householdId ?? "" }}
          >
            <ArrowLeftRight />
            <span>精算</span>
          </Link>
          <Link
            className={page === "settings" ? "dock-active" : ""}
            aria-current={page === "settings" ? "page" : undefined}
            to="/households/$householdId/settings"
            params={{ householdId: householdId ?? "" }}
          >
            <Settings2 />
            <span>設定</span>
          </Link>
        </nav>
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
    | "/households/$householdId/settlement"
    | "/households/$householdId/imports"
    | "/households/$householdId/settings";
  householdId: string;
}) {
  return (
    <Link
      className={`nav-item ${active ? "nav-active" : ""}`}
      to={to}
      params={{ householdId }}
      aria-current={active ? "page" : undefined}
    >
      {icon}
      <span>{label}</span>
      {active && <i />}
    </Link>
  );
}

function pageTitle(page: AppPage) {
  return (
    {
      home: "ホーム",
      ledger: "帳簿",
      new: "買い物を追加",
      settlement: "精算",
      analysis: "支出内訳",
      imports: "証憑",
      settings: "設定",
    } as Record<AppPage, string>
  )[page];
}

function EmptyHousehold({
  households,
  onSelect,
  onCreated,
}: {
  households: Array<{ id: string; name: string }>;
  onSelect: (id: string) => void;
  onCreated: (id: string) => void;
}) {
  const [name, setName] = useState("");
  const [creationError, setCreationError] = useState("");
  const [pending, setPending] = useState(false);
  const create = async (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    const value = name.trim();
    if (pending || !value) return;
    setCreationError("");
    setPending(true);
    try {
      const household = await createHousehold({ name: value, memberNames: [] });
      onCreated(household.id);
    } catch (reason) {
      setCreationError(errorMessage(reason));
    } finally {
      setPending(false);
    }
  };
  return (
    <section className="welcome-panel">
      <h1>家計簿</h1>
      {households.length > 0 && (
        <div className="household-options">
          {households.map((item) => (
            <button
              key={item.id}
              className="household-option"
              type="button"
              onClick={() => onSelect(item.id)}
            >
              <span className="household-avatar">{item.name.slice(0, 1)}</span>
              <b>{item.name}</b>
              <ChevronRight />
            </button>
          ))}
        </div>
      )}
      <form className="create-household" onSubmit={create}>
        <label>
          家計簿名
          <input
            value={name}
            onChange={(event) => setName(event.currentTarget.value)}
            disabled={pending}
            required
          />
        </label>
        <button className="button button-primary" type="submit" disabled={pending || !name.trim()}>
          家計簿を作成 <Plus size={16} aria-hidden="true" />
        </button>
        {creationError && <output className="inline-error">{creationError}</output>}
      </form>
    </section>
  );
}
