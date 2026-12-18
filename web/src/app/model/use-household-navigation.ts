import { useBlocker, useNavigate, useParams, useRouterState } from "@tanstack/react-router";
import { useCallback, useLayoutEffect, useRef } from "react";

import { useConfirm } from "../../shared/ui";
import { isAppPage, type AppPage } from "../app-page";
import { hasSameNavigationTarget, type UnsavedChangesRegistry } from "../household-route-context";

export function useHouseholdNavigation(unsavedChangesRegistry: UnsavedChangesRegistry) {
  const navigate = useNavigate({ from: "/" });
  const params = useParams({ strict: false });
  const householdId = "householdId" in params ? params.householdId : undefined;
  const pathname = useRouterState({ select: (state) => state.location.pathname });
  const page = appPageFromPath(pathname);
  const currentRoute = useRef({ householdId, page });
  // 購入作成画面から戻る先。new/draft を保存すると「戻る」が同じ画面へループするため除外する。
  const purchaseCreatePreviousPage = useRef<Exclude<AppPage, "new" | "draft">>("home");

  useLayoutEffect(() => {
    currentRoute.current = { householdId, page };
  }, [householdId, page]);

  const confirm = useConfirm();
  useBlocker({
    shouldBlockFn: async ({ current, next }) => {
      if (hasSameNavigationTarget(current, next)) return false;
      if (!unsavedChangesRegistry.hasUnsavedChanges()) return false;
      return !(await confirm({
        title: "未保存の変更を破棄しますか？",
        confirmLabel: "破棄する",
        tone: "danger",
      }));
    },
    enableBeforeUnload: false,
  });

  const navigateToHouseholdPage = useCallback(
    (id: string, nextPage: AppPage, replace = false, ignoreBlocker = false) => {
      const toByPage = {
        home: "/households/$householdId",
        ledger: "/households/$householdId/ledger",
        new: "/households/$householdId/new",
        draft: "/households/$householdId/new",
        settlement: "/households/$householdId/settlement",
        analysis: "/households/$householdId/analysis",
        imports: "/households/$householdId/imports",
        settings: "/households/$householdId/settings",
      } as const;
      void navigate({
        to: toByPage[nextPage],
        params: { householdId: id },
        replace,
        ignoreBlocker,
      });
    },
    [navigate],
  );

  const navigateToPage = useCallback(
    (nextPage: AppPage) => {
      if (page === nextPage) return;
      if (nextPage === "new" && page !== "new" && page !== "draft") {
        purchaseCreatePreviousPage.current = page;
      }
      if (householdId) navigateToHouseholdPage(householdId, nextPage);
    },
    [page, householdId, navigateToHouseholdPage],
  );

  const getCurrentPage = useCallback(() => currentRoute.current.page, []);
  const getCurrentHouseholdId = useCallback(() => currentRoute.current.householdId, []);
  const onNavigateToPurchase = useCallback(() => {
    if (page !== "new" && page !== "draft") purchaseCreatePreviousPage.current = page;
  }, [page]);
  const onBackFromPurchase = useCallback(
    () => navigateToPage(purchaseCreatePreviousPage.current),
    [navigateToPage],
  );

  return {
    householdId,
    page,
    pathname,
    navigateToHouseholdPage,
    navigateToPage,
    getCurrentPage,
    getCurrentHouseholdId,
    onNavigateToPurchase,
    onBackFromPurchase,
  };
}

function appPageFromPath(pathname: string): AppPage {
  if (/^\/households\/[^/]+\/drafts\/[^/]+\/?$/.test(pathname)) return "draft";
  const child = /^\/households\/[^/]+\/([^/]+)\/?$/.exec(pathname)?.[1];
  return isAppPage(child) ? child : "home";
}
