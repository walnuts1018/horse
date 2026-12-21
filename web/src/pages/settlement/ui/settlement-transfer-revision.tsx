import { useEffect, useRef, useState } from "react";

import type { SettlementActivityEntry } from "../model/settlement-activity";

import { makeIdempotencyKey, type Household } from "../../../shared/api";
import {
  errorMessage,
  formatTokyoDate,
  formatTokyoDateTimeLocal,
  parseTokyoDateTimeLocal,
} from "../../../shared/lib";
import { ConfirmDialog, InlineError } from "../../../shared/ui";
import {
  formatSettlementYen,
  normalizeSettlementYen,
  parseSettlementYen,
} from "../model/settlement-view";

export function SettlementTransferRevision({
  household,
  entry,
  action,
  onClose,
  onReload,
  onSaved,
  trigger,
  fallbackFocus,
}: {
  household: Household;
  entry: SettlementActivityEntry;
  action: "update" | "cancel";
  onClose: () => void;
  onReload: () => void;
  onSaved: (action: "update" | "cancel") => void;
  trigger: HTMLElement;
  fallbackFocus: () => HTMLElement | null;
}) {
  const deposit = entry.kind === "SHARED_DEPOSIT";
  const cancelling = action === "cancel";
  const initialKind = deposit
    ? "shared_deposit"
    : entry.kind === "GIFT"
      ? "gift"
      : "settlement_transfer";
  const initialTime = formatTokyoDateTimeLocal(entry.occurredAt);
  const [kind, setKind] = useState(initialKind);
  const [from, setFrom] = useState(entry.fromMemberId);
  const [to, setTo] = useState(entry.toMemberId ?? "");
  const [amount, setAmount] = useState(String(entry.amountYen));
  const [occurred, setOccurred] = useState(initialTime);
  const [latestTime, setLatestTime] = useState(Date.now);
  const [description, setDescription] = useState(entry.description ?? "");
  const [reason, setReason] = useState("");
  const [confirming, setConfirming] = useState(cancelling);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  const [conflict, setConflict] = useState(false);
  const reloadButton = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (conflict) reloadButton.current?.focus();
  }, [conflict]);
  const didCancel = useRef(false);
  const attempt = useRef<{ body: string; key: string } | null>(null);
  const parsedAmount = parseSettlementYen(amount);
  const timestamp = occurred === initialTime ? entry.occurredAt : parseTokyoDateTimeLocal(occurred);
  const validMember = (id: string) => household.members.some((member) => member.id === id);
  const changed =
    kind !== initialKind ||
    from !== entry.fromMemberId ||
    to !== (entry.toMemberId ?? "") ||
    parsedAmount !== entry.amountYen ||
    occurred !== initialTime ||
    description.trim() !== (entry.description ?? "");
  const settlementChanged =
    !cancelling &&
    (kind !== initialKind ||
      from !== entry.fromMemberId ||
      to !== (entry.toMemberId ?? "") ||
      parsedAmount !== entry.amountYen ||
      occurred !== initialTime);
  const future = timestamp !== null && Date.parse(timestamp) > latestTime;
  const issue = cancelling
    ? ""
    : !changed
      ? "変更はありません。"
      : parsedAmount === null
        ? "金額を1円以上の整数で入力してください。"
        : !timestamp || future
          ? "現在以前の日時を指定してください。"
          : !validMember(from) || (!deposit && !validMember(to))
            ? "家計簿のメンバーを選んでください。"
            : !deposit && from === to
              ? "送金した人と受け取った人は別のメンバーにしてください。"
              : "";
  const reasonIssue = !reason.trim()
    ? cancelling
      ? "取消理由を入力してください。"
      : "変更の理由を入力してください。"
    : "";
  const hint = issue || reasonIssue;
  const person = (id: string, fallback: string) => {
    const member = household.members.find((candidate) => candidate.id === id);
    if (!member) return fallback ? `${fallback}（退会済み）` : "";
    const namesakes = household.members.filter(
      ({ displayName }) => displayName === member.displayName,
    );
    if (namesakes.length < 2) return member.displayName;
    const sameRole = namesakes.filter(({ role }) => role === member.role);
    const qualifier = member.role === "OWNER" ? "オーナー" : "メンバー";
    const position =
      sameRole.length > 1 ? ` ${sameRole.findIndex((candidate) => candidate.id === id) + 1}` : "";
    return `${member.displayName}（${qualifier}${position}）`;
  };

  async function save() {
    if (pending || hint || conflict) return;
    setError("");
    if (!confirming) {
      setConfirming(true);
      return;
    }
    const fields = {
      household_id: household.id,
      expected_revision: entry.revision,
      action,
      shared_deposit: deposit,
      reason: reason.trim(),
      replacement: cancelling
        ? null
        : {
            kind,
            from_member_id: from,
            to_member_id: deposit ? null : to,
            amount_yen: parsedAmount,
            occurred_at: timestamp,
            description: description.trim(),
          },
    };
    const body = JSON.stringify(fields);
    if (attempt.current?.body !== body) {
      attempt.current = { body, key: makeIdempotencyKey() };
    }
    setPending(true);
    try {
      const response = await fetch(`/transfers/${encodeURIComponent(entry.recordId)}/revision`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ ...fields, idempotency_key: attempt.current.key }),
      });
      const payload: unknown = await response.json().catch(() => null);
      if (!response.ok) {
        if (response.status === 409 || response.status === 404) {
          setConflict(true);
          throw new Error("入出金の記録が変わりました。履歴を更新してください。");
        }
        throw new Error(
          typeof payload === "object" &&
            payload !== null &&
            "error" in payload &&
            typeof payload.error === "string"
            ? payload.error
            : "変更を保存できませんでした。",
        );
      }
      if (
        typeof payload !== "object" ||
        payload === null ||
        !("revision" in payload) ||
        payload.revision !== entry.revision + 1
      ) {
        throw new Error("保存の結果を確認できませんでした。");
      }
      didCancel.current = cancelling;
      onSaved(action);
      onClose();
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      setPending(false);
    }
  }

  const members = (selected: string, name: string) => (
    <>
      {!validMember(selected) && selected && <option value={selected}>{name}（退会済み）</option>}
      {household.members.map(({ id, displayName }) => (
        <option key={id} value={id}>
          {person(id, displayName)}
        </option>
      ))}
    </>
  );
  const original = `${formatTokyoDate(entry.occurredAt)} · ${entry.fromMemberName}${entry.toMemberName ? ` → ${entry.toMemberName}` : ""} · ${formatSettlementYen(entry.amountYen)}`;
  const fields = [
    {
      label: "種類",
      before: initialKind === "gift" ? "贈与" : "精算送金",
      after: kind === "gift" ? "贈与" : "精算送金",
    },
    {
      label: deposit ? "入金した人" : "送金した人",
      before: person(entry.fromMemberId, entry.fromMemberName),
      after: person(from, ""),
      changed: from !== entry.fromMemberId,
    },
    ...(!deposit
      ? [
          {
            label: "受け取った人",
            before: person(entry.toMemberId ?? "", entry.toMemberName ?? ""),
            after: person(to, ""),
            changed: to !== (entry.toMemberId ?? ""),
          },
        ]
      : []),
    {
      label: "日時（日本時間）",
      before: initialTime.replace("T", " "),
      after: occurred.replace("T", " "),
    },
    {
      label: "金額",
      before: formatSettlementYen(entry.amountYen),
      after: parsedAmount === null ? "" : formatSettlementYen(parsedAmount),
    },
    { label: "メモ", before: entry.description ?? "", after: description.trim() },
  ].filter(({ before, after, changed: fieldChanged }) => fieldChanged ?? before !== after);

  return (
    <ConfirmDialog
      open
      title={cancelling ? "入出金の記録を取り消す" : "入出金を編集"}
      description={
        confirming && !cancelling ? `${formatTokyoDate(entry.occurredAt)}の入出金` : original
      }
      tone={cancelling ? "danger" : "primary"}
      confirmLabel={
        pending ? "保存中…" : cancelling ? "記録を取り消す" : confirming ? "保存" : "変更を確認"
      }
      cancelLabel={confirming && !cancelling && !conflict ? "編集に戻る" : "閉じる"}
      confirmDisabled={pending || Boolean(hint) || conflict}
      cancelDisabled={pending}
      finalFocus={() => (!didCancel.current && trigger.isConnected ? trigger : fallbackFocus())}
      onOpenChange={(open) => {
        if (open || pending) return;
        if (confirming && !cancelling && !conflict) setConfirming(false);
        else onClose();
      }}
      onConfirm={() => void save()}
    >
      <div className="dialog-form transfer-revision-fields">
        {confirming ? (
          <>
            {!cancelling && (
              <dl className="transfer-revision-changes">
                {fields.map(({ label, before, after }) => (
                  <div key={label}>
                    <dt>{label}</dt>
                    <dd>
                      <span>
                        <small>変更前</small>
                        {before || "なし"}
                      </span>
                      <span>
                        <small>変更後</small>
                        {after || "なし"}
                      </span>
                    </dd>
                  </div>
                ))}
                <div>
                  <dt>変更の理由</dt>
                  <dd>{reason.trim()}</dd>
                </div>
              </dl>
            )}
            {cancelling ? (
              <p>
                {entry.kind === "REPAYMENT"
                  ? "取り消した金額を貸付残高に戻します。"
                  : entry.affectsSettlement
                    ? "この記録を精算から除きます。"
                    : "この記録を取り消します。"}{" "}
                実際の入出金は行われません。
              </p>
            ) : settlementChanged && (entry.affectsSettlement || kind === "settlement_transfer") ? (
              <p>保存後に精算を再計算します。</p>
            ) : null}
          </>
        ) : (
          <>
            {!deposit && (
              <label className="settlement-account-select">
                <span>送金の種類</span>
                <select
                  value={kind}
                  onChange={(event) => {
                    const value = event.currentTarget.value;
                    if (value === "gift" || value === "settlement_transfer") setKind(value);
                  }}
                >
                  <option value="settlement_transfer">精算送金</option>
                  <option value="gift">贈与（精算対象外）</option>
                </select>
              </label>
            )}
            <label className="settlement-account-select">
              <span>{deposit ? "入金した人" : "送金した人"}</span>
              <select value={from} onChange={(event) => setFrom(event.currentTarget.value)}>
                {members(from, entry.fromMemberName)}
              </select>
            </label>
            {!deposit && (
              <label className="settlement-account-select">
                <span>受け取った人</span>
                <select value={to} onChange={(event) => setTo(event.currentTarget.value)}>
                  {members(to, entry.toMemberName ?? "")}
                </select>
              </label>
            )}
            <label className="settlement-account-select">
              <span>日時（日本時間）</span>
              <input
                type="datetime-local"
                max={formatTokyoDateTimeLocal(new Date(latestTime).toISOString())}
                aria-invalid={!timestamp || future || undefined}
                value={occurred}
                onChange={(event) => {
                  setLatestTime(Date.now());
                  setOccurred(event.currentTarget.value);
                }}
              />
            </label>
            <label className="settlement-account-select">
              <span>金額（円）</span>
              <input
                type="text"
                inputMode="numeric"
                value={amount}
                aria-invalid={parsedAmount === null || undefined}
                onChange={(event) => setAmount(normalizeSettlementYen(event.currentTarget.value))}
              />
            </label>
            <label className="settlement-account-select">
              <span>メモ</span>
              <input
                type="text"
                maxLength={200}
                value={description}
                onChange={(event) => setDescription(event.currentTarget.value)}
              />
            </label>
          </>
        )}
        {(!confirming || cancelling) && (
          <label className="settlement-account-select">
            <span>{cancelling ? "取消理由" : "変更の理由"}</span>
            <input
              type="text"
              maxLength={200}
              value={reason}
              disabled={pending || conflict}
              onChange={(event) => setReason(event.currentTarget.value)}
            />
          </label>
        )}
        {error ? (
          <InlineError message={error} />
        ) : !confirming || cancelling ? (
          <p className="settlement-action-hint" aria-live="polite">
            {hint}
          </p>
        ) : null}
        {conflict && (
          <button
            ref={reloadButton}
            className="button button-soft"
            type="button"
            onClick={() => {
              onReload();
              onClose();
            }}
          >
            履歴を更新
          </button>
        )}
      </div>
    </ConfirmDialog>
  );
}
