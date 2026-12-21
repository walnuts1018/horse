import { Link } from "@tanstack/react-router";
import { ChevronRight, Plus } from "lucide-react";
import { startTransition, Suspense, useEffect, useMemo, useState } from "react";
import { useLazyLoadQuery } from "react-relay";

import type { Household, HomeDashboardQuery, Purchase } from "../../../shared/api";

import { useHouseholdPurchases } from "../../../entities/purchase";
import { japanMonth, formatYen } from "../../../shared/lib";
import { RetryBoundary } from "../../../shared/ui";
import { homeDashboardQuery } from "../model/home-summary";
import { HomeMcpSetup } from "./home-mcp-setup";

import "./home-page.css";

const countFormat = new Intl.NumberFormat("ja-JP");
const shortDateFormat = new Intl.DateTimeFormat("ja-JP", {
  month: "numeric",
  day: "numeric",
  timeZone: "Asia/Tokyo",
});
const longDateFormat = new Intl.DateTimeFormat("ja-JP", {
  year: "numeric",
  month: "numeric",
  day: "numeric",
  timeZone: "Asia/Tokyo",
});
const sum = (numbers: number[]) => numbers.reduce((total, value) => total + value, 0);
const millisecondsUntilJapanMidnight = (date: Date) => {
  const parts = new Intl.DateTimeFormat("en-US", {
    timeZone: "Asia/Tokyo",
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
    hourCycle: "h23",
  }).formatToParts(date);
  const getPart = (type: Intl.DateTimeFormatPartTypes) =>
    Number(parts.find((part) => part.type === type)?.value ?? 0);
  const elapsedToday = getPart("hour") * 60 * 60 + getPart("minute") * 60 + getPart("second");
  return (24 * 60 * 60 - elapsedToday) * 1000 - date.getMilliseconds();
};
function useHomeCalendar() {
  const [today, setToday] = useState(() => new Date());
  const [refreshKey, setRefreshKey] = useState(0);
  useEffect(() => {
    let midnightTimer: number;
    function refresh() {
      startTransition(() => {
        setToday(new Date());
        setRefreshKey((key) => key + 1);
      });
      window.clearTimeout(midnightTimer);
      midnightTimer = window.setTimeout(refresh, millisecondsUntilJapanMidnight(new Date()));
    }
    const handleVisibilityChange = () => {
      if (document.visibilityState === "visible") refresh();
    };
    midnightTimer = window.setTimeout(refresh, millisecondsUntilJapanMidnight(new Date()));
    document.addEventListener("visibilitychange", handleVisibilityChange);
    return () => {
      window.clearTimeout(midnightTimer);
      document.removeEventListener("visibilitychange", handleVisibilityChange);
    };
  }, []);
  return { currentMonth: japanMonth(today), refreshKey };
}

export function HomePage({
  household,
  onNavigateToPurchase,
}: {
  household: Household;
  onNavigateToPurchase: () => void;
}) {
  const { currentMonth, refreshKey } = useHomeCalendar();
  return (
    <div className="home-page">
      <header className="home-toolbar">
        <h1>{household.name}</h1>
        <AddPurchaseLink householdId={household.id} onActivate={onNavigateToPurchase} />
      </header>
      <section className="home-metrics" aria-label="今月の家計">
        <RetryBoundary
          key={household.id}
          className="home-metrics-error"
          message="今月の集計を取得できませんでした"
        >
          <Suspense fallback={<HomeMetricsPlaceholder />}>
            <HomeMetrics
              householdId={household.id}
              currentMonth={currentMonth}
              refreshKey={refreshKey}
            />
          </Suspense>
        </RetryBoundary>
      </section>
      <section className="home-recent" aria-labelledby="recent-purchases">
        <h2 id="recent-purchases">最近の買い物</h2>
        <RetryBoundary
          key={household.id}
          className="home-recent-status"
          message="買い物を取得できませんでした"
        >
          <Suspense fallback={<output className="panel home-recent-status">読み込み中…</output>}>
            <RecentPurchases householdId={household.id} currentYear={currentMonth.slice(0, 4)} />
          </Suspense>
        </RetryBoundary>
      </section>
      <HomeMcpSetup />
    </div>
  );
}

function HomeMetricsPlaceholder() {
  return (
    <output className="home-metrics-placeholder" aria-label="今月の集計を取得中">
      <span className="home-metric">
        <span>未確認</span>
        <strong>—</strong>
      </span>
      <span className="home-metric">
        <span>今月の支出</span>
        <strong>—</strong>
      </span>
    </output>
  );
}

function HomeMetrics({
  householdId,
  currentMonth,
  refreshKey,
}: {
  householdId: string;
  currentMonth: string;
  refreshKey: number;
}) {
  const dashboardVariables = useMemo(
    () => ({
      householdId,
      from: currentMonth,
      to: currentMonth,
    }),
    [currentMonth, householdId],
  );
  const dashboard = useLazyLoadQuery<HomeDashboardQuery>(homeDashboardQuery, dashboardVariables, {
    fetchPolicy: "store-and-network",
    fetchKey: refreshKey,
  });
  const monthTotal = sum(
    dashboard.monthlyCategorySpending
      .filter((entry) => entry.period === currentMonth)
      .map((entry) => entry.amountYen),
  );
  return (
    <>
      <Link
        className="home-metric"
        to="/households/$householdId/review"
        params={{ householdId }}
        search={{ tab: "purchases" }}
      >
        <span>未確認</span>
        <strong>{countFormat.format(dashboard.pendingPurchases.totalCount)}件</strong>
        <ChevronRight size={16} aria-hidden="true" />
      </Link>
      <Link
        className="home-metric"
        to="/households/$householdId/analysis"
        params={{ householdId }}
        search={{ month: currentMonth }}
      >
        <span>今月の支出</span>
        <strong>{formatYen(monthTotal)}</strong>
        <ChevronRight size={16} aria-hidden="true" />
      </Link>
    </>
  );
}

function RecentPurchases({
  householdId,
  currentYear,
}: {
  householdId: string;
  currentYear: string;
}) {
  const { purchases } = useHouseholdPurchases(householdId, 8);
  return purchases.length ? (
    <>
      <Link
        className="text-button home-recent-all"
        aria-label="帳簿ですべて見る"
        to="/households/$householdId/ledger"
        params={{ householdId }}
      >
        すべて見る <ChevronRight size={15} aria-hidden="true" />
      </Link>
      <ul className="panel recent-panel">
        {purchases.slice(0, 8).map((purchase) => (
          <li key={purchase.id}>
            <PurchaseRow householdId={householdId} purchase={purchase} currentYear={currentYear} />
          </li>
        ))}
      </ul>
    </>
  ) : (
    <p className="panel home-recent-status">買い物はまだありません</p>
  );
}

function AddPurchaseLink({
  householdId,
  onActivate,
}: {
  householdId: string;
  onActivate: () => void;
}) {
  return (
    <Link
      className="button button-primary"
      to="/households/$householdId/new"
      params={{ householdId }}
      onClick={onActivate}
    >
      <Plus size={17} aria-hidden="true" /> 買い物を追加
    </Link>
  );
}

function PurchaseRow({
  householdId,
  purchase,
  currentYear,
}: {
  householdId: string;
  purchase: Purchase;
  currentYear: string;
}) {
  const merchant = purchase.merchant.trim();
  const [firstItem] = purchase.items;
  const remainingItems = merchant ? purchase.items : purchase.items.slice(1);
  const itemSummary = remainingItems
    .slice(0, 2)
    .map((item) => item.name)
    .join("、");
  const extraItemCount = Math.max(0, remainingItems.length - 2);
  const summary = [
    merchant ? "" : "店名なし",
    itemSummary,
    extraItemCount > 0 ? `ほか${extraItemCount}品` : "",
  ]
    .filter(Boolean)
    .join(" ");
  const occurredAt = new Date(purchase.occurredAt);
  const dateFormat =
    japanMonth(occurredAt).slice(0, 4) === currentYear ? shortDateFormat : longDateFormat;
  return (
    <Link
      className="purchase-row"
      to="/households/$householdId/ledger"
      params={{ householdId }}
      search={{ purchaseId: purchase.id, recordMode: "purchases", viewMode: "purchases" }}
    >
      <div className="purchase-description">
        <b>{merchant || firstItem?.name || "買い物"}</b>
        {purchase.reviewStatus === "PENDING" && <small className="purchase-state">未確認</small>}
        {summary && <span>{summary}</span>}
      </div>
      <div className="purchase-meta">
        <b>{formatYen(purchase.totalYen)}</b>
        <time dateTime={purchase.occurredAt}>{dateFormat.format(occurredAt)}</time>
      </div>
    </Link>
  );
}
