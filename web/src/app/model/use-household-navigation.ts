import {
  useBlocker,
  useNavigate,
  useParams,
  useRouter,
  useRouterState,
} from "@tanstack/react-router";
import { useCallback, useLayoutEffect, useRef } from "react";

import { useConfirm } from "../../shared/ui";
import { isAppPage, type AppPage } from "../app-page";
import { hasSameNavigationTarget, type UnsavedChangesRegistry } from "../household-route-context";

export function useHouseholdNavigation(unsavedChangesRegistry: UnsavedChangesRegistry) {
  const navigate = useNavigate({ from: "/" });
  const router = useRouter();
  const params = useParams({ strict: false });
  const householdId = "householdId" in params ? params.householdId : undefined;
  const pathname = useRouterState({ select: (state) => state.location.pathname });
  const page = appPageFromPath(pathname);
  const currentRoute = useRef({ householdId, page });
  const purchaseReturn = useRef<{ householdId: string; href: string } | null>(null);

  useLayoutEffect(() => {
    if (currentRoute.current.householdId !== householdId) purchaseReturn.current = null;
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

  const onNavigateToPurchase = useCallback(() => {
    if (householdId && page !== "new" && page !== "draft") {
      purchaseReturn.current = { householdId, href: router.state.location.href };
    }
  }, [householdId, page, router]);

  const navigateToPage = useCallback(
    (nextPage: AppPage) => {
      if (page === nextPage || !householdId) return;
      if (nextPage === "new") onNavigateToPurchase();
      navigateToHouseholdPage(householdId, nextPage);
    },
    [page, householdId, navigateToHouseholdPage, onNavigateToPurchase],
  );

  const getCurrentPage = useCallback(() => currentRoute.current.page, []);
  const getCurrentHouseholdId = useCallback(() => currentRoute.current.householdId, []);
  const onBackFromPurchase = useCallback(() => {
    const origin = purchaseReturn.current;
    if (origin && origin.householdId === householdId) {
      void navigate({ href: origin.href });
    } else {
      navigateToPage("home");
    }
  }, [householdId, navigate, navigateToPage]);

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
