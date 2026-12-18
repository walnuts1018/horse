import { Link } from "@tanstack/react-router";
import { Camera, ChevronRight, ClipboardCheck, Plus, ShoppingBasket, Upload } from "lucide-react";
import { startTransition, useEffect, useMemo, useState } from "react";
import { useLazyLoadQuery } from "react-relay";

import { accountBalancesQuery } from "../../../entities/ledger";
import { useHouseholdPurchases } from "../../../entities/purchase";
import {
  isSharedPool,
  type AccountBalancesQuery,
  type Household,
  type HomeDashboardQuery,
  type Purchase,
} from "../../../shared/api";
import { japanMonth } from "../../../shared/lib";
import { homeDashboardQuery } from "../model/home-summary";
import { summarizeSettlementDues } from "../model/settlement-dues";
import { SetupGuidance } from "./setup-guidance";

import "./home-page.css";

const yen = (amount = 0) =>
  new Intl.NumberFormat("ja-JP", {
    style: "currency",
    currency: "JPY",
    maximumFractionDigits: 0,
  }).format(amount);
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
      period: currentMonth,
    }),
    [currentMonth, household.id],
  );
  const dashboard = useLazyLoadQuery<HomeDashboardQuery>(homeDashboardQuery, dashboardVariables, {
    fetchPolicy: "network-only",
    fetchKey: refreshKey,
  });
  const accountBalances = useLazyLoadQuery<AccountBalancesQuery>(
    accountBalancesQuery,
    { householdId: household.id },
    { fetchPolicy: "network-only", fetchKey: refreshKey },
  );
  const monthTotal = sum(
    dashboard.monthlyCategorySpending
      .filter((entry) => entry.period === currentMonth)
      .map((entry) => Number(entry.amountYen)),
  );
  const settlement = dashboard.settlement;
  const settlementDues = summarizeSettlementDues(
    settlement.lines.map((line) => ({ amountDueYen: Number(line.amountDueYen) })),
  );
  const accountBalanceById = new Map(
    accountBalances.accountBalances.map((balance) => [
      balance.accountId,
      Number(balance.balanceYen),
    ]),
  );
  const sharedPoolIds = new Set(household.pools.filter(isSharedPool).map((pool) => pool.id));
  const sharedAccounts = household.accounts.filter(
    (account) => account.poolId != null && sharedPoolIds.has(account.poolId),
  );
  const sharedBalance = sum(
    sharedAccounts.map((account) => accountBalanceById.get(account.id) ?? 0),
  );
  const hasRecords =
    purchases.length > 0 ||
    dashboard.pendingPurchases.totalCount > 0 ||
    monthTotal !== 0 ||
    settlement.__typename === "ClosedSettlement" ||
    settlementDues.fundingDueYen !== 0 ||
    settlementDues.creditYen !== 0 ||
    accountBalances.accountBalances.some(({ balanceYen }) => Number(balanceYen) !== 0);
  if (!hasRecords) {
    return (
      <div className="home-page">
        <header className="home-toolbar">
          <h1>{household.name}</h1>
        </header>
        <section className="home-first-purchase" aria-labelledby="first-purchase-title">
          <span className="home-first-purchase-icon" aria-hidden="true">
            <ShoppingBasket size={26} strokeWidth={1.6} />
          </span>
          <h2 id="first-purchase-title">最初の買い物</h2>
          <AddPurchaseLink householdId={household.id} onActivate={onNavigateToPurchase} />
        </section>
      </div>
    );
  }
  return (
    <div className="home-page">
      <header className="home-toolbar">
        <h1>{household.name}</h1>
        <AddPurchaseLink householdId={household.id} onActivate={onNavigateToPurchase} />
      </header>
      {dashboard.pendingPurchases.totalCount > 0 && (
        <Link
          className="home-review-link"
          to="/households/$householdId/ledger"
          params={{ householdId: household.id }}
          search={{ recordMode: "purchases", viewMode: "purchases", reviewStatusFilter: "PENDING" }}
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
        >
          <span>{Number(currentMonth.slice(5))}月の支出</span>
          <strong>{yen(monthTotal)}</strong>
          <ChevronRight size={16} aria-hidden="true" />
        </Link>
        <Link
          className="home-metric"
          to="/households/$householdId/settlement"
          params={{ householdId: household.id }}
        >
          <span>次回入金</span>
          <strong>{yen(settlementDues.fundingDueYen)}</strong>
          <ChevronRight size={16} aria-hidden="true" />
          {settlement.__typename === "ClosedSettlement" ? (
            <small>締め済み</small>
          ) : settlementDues.creditYen > 0 ? (
            <small>過払い {yen(settlementDues.creditYen)}</small>
          ) : null}
        </Link>
        {sharedAccounts.length > 0 && (
          <Link
            className="home-metric home-metric-balance"
            to="/households/$householdId/settings"
            params={{ householdId: household.id }}
            search={{ tab: "accounts" }}
          >
            <span>共有口座残高</span>
            <strong>{yen(sharedBalance)}</strong>
            <ChevronRight size={16} aria-hidden="true" />
          </Link>
        )}
      </section>
      <nav className="home-document-actions" aria-label="証憑">
        <Link
          className="button button-soft"
          to="/households/$householdId/imports"
          params={{ householdId: household.id }}
          search={{ capture: "1" }}
        >
          <Camera size={18} aria-hidden="true" /> レシート撮影
        </Link>
        <Link
          className="button button-soft"
          to="/households/$householdId/imports"
          params={{ householdId: household.id }}
        >
          <Upload size={18} aria-hidden="true" /> 証憑を登録
        </Link>
      </nav>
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
      <SetupGuidance household={household} />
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
        <b>{yen(purchase.totalYen)}</b>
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
