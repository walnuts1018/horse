import { startTransition, useCallback, useEffect, useEffectEvent, useRef, useState } from "react";

import { subscribeHouseholdEvents } from "../../../shared/api";
import { errorMessage, japanMonth } from "../../../shared/lib";
import { readSettlement, type SettlementWithEvidence } from "../api/read-settlement";

export type SettlementSnapshot = {
  householdId: string;
  period: string;
  value: SettlementWithEvidence;
};

export function useSettlementPeriod(householdId: string, refreshLedger: () => void) {
  const [period, setPeriod] = useState(() => japanMonth(new Date()));
  const [snapshot, setSnapshot] = useState<SettlementSnapshot | null>(null);
  const [loadError, setLoadError] = useState("");
  const loadRequest = useRef(0);
  const currentSettlement = snapshot?.householdId === householdId ? snapshot.value : null;
  const settlement = snapshot?.period === period ? currentSettlement : null;

  const inFlight = useRef(new Map<string, Promise<void>>());
  const load = useCallback(
    (refreshActivity = true) => {
      const request = ++loadRequest.current;
      const key = `${householdId}:${period}`;
      const previous = inFlight.current.get(key) ?? Promise.resolve();
      // Relayは同じ変数の進行中クエリを共有するため、その結果を更新後の取得に再利用しない。
      const completed = previous.then(async () => {
        if (request !== loadRequest.current) return;
        setLoadError("");
        try {
          if (refreshActivity) startTransition(refreshLedger);
          const value = await readSettlement(householdId, period);
          if (request === loadRequest.current) setSnapshot({ householdId, period, value });
        } catch (reason) {
          if (request === loadRequest.current) setLoadError(errorMessage(reason));
        }
      });
      inFlight.current.set(key, completed);
      void completed.finally(() => {
        if (inFlight.current.get(key) === completed) inFlight.current.delete(key);
      });
      return completed;
    },
    [householdId, period, refreshLedger],
  );

  const refreshOnActivity = useEffectEvent((activity: boolean) => void load(activity));

  useEffect(() => {
    // 初回と月切替では精算を取り直し、変更のない記録一覧には再取得をかけない。
    void load(false);
  }, [load]);

  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    let activityChanged = false;
    const schedule = (activity: boolean) => {
      // 接続直後の再取得を含め、連続イベントは最後の1件の取得にまとめる。
      loadRequest.current += 1;
      activityChanged ||= activity;
      clearTimeout(timer);
      timer = setTimeout(() => {
        refreshOnActivity(activityChanged);
        activityChanged = false;
      }, 100);
    };
    const disconnect = subscribeHouseholdEvents(householdId, {
      onConnect: () => schedule(true),
      onEvent: (type) => {
        const activity =
          type === "funding.recorded" ||
          type === "funding.updated" ||
          type === "funding.cancelled" ||
          type === "transfer.recorded" ||
          type === "transfer.updated" ||
          type === "transfer.cancelled";
        if (activity || type.startsWith("purchase.") || type.startsWith("household.member.")) {
          schedule(activity);
        }
      },
    });
    const refreshWhenVisible = () => {
      if (document.visibilityState === "visible" && navigator.onLine) schedule(true);
    };
    window.addEventListener("focus", refreshWhenVisible);
    window.addEventListener("online", refreshWhenVisible);
    window.addEventListener("pageshow", refreshWhenVisible);
    document.addEventListener("visibilitychange", refreshWhenVisible);
    return () => {
      disconnect();
      clearTimeout(timer);
      window.removeEventListener("focus", refreshWhenVisible);
      window.removeEventListener("online", refreshWhenVisible);
      window.removeEventListener("pageshow", refreshWhenVisible);
      document.removeEventListener("visibilitychange", refreshWhenVisible);
    };
  }, [householdId]);

  return { load, loadError, period, setPeriod, settlement, currentSettlement };
}
