import { Link } from "@tanstack/react-router";
import { ChevronRight, ClipboardCheck, Plus, ShoppingBasket } from "lucide-react";
import { startTransition, useEffect, useMemo, useState } from "react";
import { useLazyLoadQuery } from "react-relay";

import type { Household, HomeDashboardQuery, Purchase } from "../../../shared/api";

import { useHouseholdPurchases } from "../../../entities/purchase";
import { japanMonth, formatYen } from "../../../shared/lib";
import { homeDashboardQuery } from "../model/home-summary";
import { HomeMcpSetup } from "./home-mcp-setup";

import "./home-page.css";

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
export function HomePage({
  household,
  onNavigateToPurchase,
}: {
  household: Household;
  onNavigateToPurchase: () => void;
}) {
  const { purchases } = useHouseholdPurchases(household.id, 8);
  const [today, setToday] = useState(() => new Date());
  const [refreshKey, setRefreshKey] = useState(0);
  const currentMonth = japanMonth(today);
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
  const dashboardVariables = useMemo(
    () => ({
      householdId: household.id,
      from: currentMonth,
      to: currentMonth,
    }),
    [currentMonth, household.id],
  );
  const dashboard = useLazyLoadQuery<HomeDashboardQuery>(homeDashboardQuery, dashboardVariables, {
    fetchPolicy: "network-only",
    fetchKey: refreshKey,
  });
  const monthTotal = sum(
    dashboard.monthlyCategorySpending
      .filter((entry) => entry.period === currentMonth)
      .map((entry) => entry.amountYen),
  );
  const hasRecords =
    purchases.length > 0 || dashboard.pendingPurchases.totalCount > 0 || monthTotal !== 0;
  return (
    <div className="home-page">
      <header className="home-toolbar">
        <h1>{household.name}</h1>
        {hasRecords && (
          <AddPurchaseLink householdId={household.id} onActivate={onNavigateToPurchase} />
        )}
      </header>
      {hasRecords ? (
        <>
          {dashboard.pendingPurchases.totalCount > 0 && (
            <Link
              className="home-review-link"
              to="/households/$householdId/review"
              params={{ householdId: household.id }}
              search={{ tab: "purchases" }}
            >
              <ClipboardCheck size={19} aria-hidden="true" />
              <span>未確認の買い物</span>
              <span className="home-review-count">{dashboard.pendingPurchases.totalCount}件</span>
              <ChevronRight size={16} aria-hidden="true" />
            </Link>
          )}
          <section className="home-metrics" aria-label="今月の家計">
            <Link
              className="home-metric"
              to="/households/$householdId/analysis"
              params={{ householdId: household.id }}
              search={{ month: currentMonth }}
            >
              <span>{Number(currentMonth.slice(5))}月の支出</span>
              <strong>{formatYen(monthTotal)}</strong>
              <ChevronRight size={16} aria-hidden="true" />
            </Link>
          </section>
          {purchases.length > 0 ? (
            <section aria-labelledby="recent-purchases">
              <div className="section-heading">
                <h2 id="recent-purchases">最近の買い物</h2>
                <Link
                  className="text-button"
                  to="/households/$householdId/ledger"
                  params={{ householdId: household.id }}
                >
                  すべて見る <ChevronRight size={15} aria-hidden="true" />
                </Link>
              </div>
              <div className="panel recent-panel">
                {purchases.slice(0, 8).map((purchase) => (
                  <PurchaseRow key={purchase.id} householdId={household.id} purchase={purchase} />
                ))}
              </div>
            </section>
          ) : (
            <section className="panel empty-state" aria-label="最近の買い物">
              <p style={{ margin: 0 }}>まだ買い物の記録がありません</p>
              <Link
                className="button button-primary"
                to="/households/$householdId/new"
                params={{ householdId: household.id }}
                onClick={onNavigateToPurchase}
              >
                <Plus size={17} aria-hidden="true" /> 最初の買い物を追加
              </Link>
            </section>
          )}
        </>
      ) : (
        <section className="home-first-purchase" aria-labelledby="first-purchase-title">
          <span className="home-first-purchase-icon" aria-hidden="true">
            <ShoppingBasket size={26} strokeWidth={1.6} />
          </span>
          <h2 id="first-purchase-title">最初の買い物</h2>
          <AddPurchaseLink householdId={household.id} onActivate={onNavigateToPurchase} />
        </section>
      )}
      <HomeMcpSetup />
    </div>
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
  return (
    <Link
      className="purchase-row"
      to="/households/$householdId/ledger"
      params={{ householdId }}
      search={{ purchaseId: purchase.id, recordMode: "purchases", viewMode: "purchases" }}
    >
      <div className="purchase-description">
        <b>{purchase.merchant || "店名なし"}</b>
        {purchase.reviewStatus === "PENDING" && <small className="purchase-state">未確認</small>}
        <span>
          {purchase.items
            .slice(0, 2)
            .map((item) => item.name)
            .join("、")}
          {purchase.items.length > 2 ? ` ほか${purchase.items.length - 2}品` : ""}
        </span>
      </div>
      <div className="purchase-meta">
        <b>{formatYen(purchase.totalYen)}</b>
        <span>
          {new Date(purchase.occurredAt).toLocaleDateString("ja-JP", {
            month: "numeric",
            day: "numeric",
            timeZone: "Asia/Tokyo",
          })}
        </span>
      </div>
    </Link>
  );
}
