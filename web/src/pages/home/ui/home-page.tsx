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
  month: "long",
  day: "numeric",
  weekday: "short",
  timeZone: "Asia/Tokyo",
});
const longDateFormat = new Intl.DateTimeFormat("ja-JP", {
  year: "numeric",
  month: "long",
  day: "numeric",
  timeZone: "Asia/Tokyo",
});
const dateKeyFormat = new Intl.DateTimeFormat("en-CA", {
  year: "numeric",
  month: "2-digit",
  day: "2-digit",
  timeZone: "Asia/Tokyo",
});
function japanDateKey(date: Date) {
  const parts = dateKeyFormat.formatToParts(date);
  return ["year", "month", "day"]
    .map((type) => parts.find((part) => part.type === type)?.value)
    .join("-");
}
const timeFormat = new Intl.DateTimeFormat("ja-JP", {
  hour: "2-digit",
  minute: "2-digit",
  hourCycle: "h23",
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
          <Suspense fallback={<HomeMetricsPlaceholder currentMonth={currentMonth} />}>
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

const spendingMonthLabel = (month: string) => `${Number(month.slice(5))}月の支出`;
const reviewStatusLabels = { PENDING: "未確認", REJECTED: "却下" } as const;

function HomeMetricsPlaceholder({ currentMonth }: { currentMonth: string }) {
  return (
    <output className="home-metrics-placeholder" aria-label="今月の集計を取得中">
      <span className="home-metric">
        <span className="home-spending-label">
          {spendingMonthLabel(currentMonth)} <small>確定分</small>
        </span>
        <strong>—</strong>
      </span>
      <span className="home-metric home-review-metric">
        <span>確認待ち</span>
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
  const pendingCount = dashboard.pendingPurchases.totalCount;
  return (
    <>
      <Link
        className="home-metric"
        to="/households/$householdId/analysis"
        params={{ householdId }}
        search={{ month: currentMonth }}
      >
        <span className="home-spending-label">
          {spendingMonthLabel(currentMonth)} <small>確定分</small>
        </span>
        <strong>{formatYen(monthTotal)}</strong>
        <ChevronRight size={16} aria-hidden="true" />
      </Link>
      {pendingCount > 0 ? (
        <Link
          className="home-metric home-review-metric"
          to="/households/$householdId/review"
          params={{ householdId }}
          search={{ tab: "purchases" }}
        >
          <span>確認待ち</span>
          <strong>{countFormat.format(pendingCount)}件</strong>
          <ChevronRight size={16} aria-hidden="true" />
        </Link>
      ) : (
        <div className="home-metric home-review-metric">
          <span>確認待ちなし</span>
        </div>
      )}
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
  const byDate = new Map<string, Purchase[]>();
  for (const purchase of purchases) {
    const dateKey = japanDateKey(new Date(purchase.occurredAt));
    const entries = byDate.get(dateKey);
    if (entries) entries.push(purchase);
    else byDate.set(dateKey, [purchase]);
  }
  return byDate.size ? (
    <>
      <Link
        className="text-button home-recent-all"
        to="/households/$householdId/ledger"
        params={{ householdId }}
      >
        帳簿を見る <ChevronRight size={15} aria-hidden="true" />
      </Link>
      <div className="panel recent-panel">
        {Array.from(byDate, ([dateKey, entries]) => {
          const date = new Date(`${dateKey}T00:00:00+09:00`);
          const dateFormat = dateKey.startsWith(currentYear) ? shortDateFormat : longDateFormat;
          return (
            <div key={dateKey} className="home-recent-day">
              <h3>
                <time dateTime={dateKey}>{dateFormat.format(date)}</time>
              </h3>
              <ul>
                {entries.map((purchase) => (
                  <li key={purchase.id}>
                    <PurchaseRow householdId={householdId} purchase={purchase} />
                  </li>
                ))}
              </ul>
            </div>
          );
        })}
      </div>
    </>
  ) : (
    <p className="home-recent-status">買い物はまだありません</p>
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

function PurchaseRow({ householdId, purchase }: { householdId: string; purchase: Purchase }) {
  const merchant = purchase.merchant.trim();
  const [firstItem] = purchase.items;
  const remainingItems = merchant ? purchase.items : purchase.items.slice(1);
  const itemSummary = remainingItems
    .slice(0, 2)
    .map((item) => item.name)
    .join("、");
  const extraItemCount = Math.max(0, remainingItems.length - 2);
  const summary = [itemSummary, extraItemCount > 0 ? `ほか${extraItemCount}品` : ""]
    .filter(Boolean)
    .join(" ");
  const status = purchase.reviewStatus;
  return (
    <Link
      className="purchase-row"
      to="/households/$householdId/ledger"
      params={{ householdId }}
      search={{ purchaseId: purchase.id, recordMode: "purchases", viewMode: "purchases" }}
    >
      <div className="purchase-description">
        <b>{merchant || firstItem?.name || "買い物"}</b>
        {summary && <span>{summary}</span>}
        {(status === "PENDING" || status === "REJECTED") && (
          <small className="purchase-state" data-status={status}>
            {reviewStatusLabels[status]}
          </small>
        )}
      </div>
      <div className="purchase-meta">
        <b>{formatYen(purchase.totalYen)}</b>
        {purchase.datePrecision === "DATE_TIME" && (
          <time dateTime={purchase.occurredAt}>
            {timeFormat.format(new Date(purchase.occurredAt))}
          </time>
        )}
      </div>
    </Link>
  );
}
