import { Dialog } from "@base-ui/react/dialog";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { NotebookPen, X } from "lucide-react";
import { useEffect, useId, useRef, useState } from "react";

import { EvidenceMemoEditor } from "../../../features/evidence-memo";
import { InlineError } from "../../../shared/ui";
import { readPurchaseMemo, updatePurchaseMemo } from "../api/purchase-memo";

import styles from "./purchase-evidence.module.css";

const editingKey = "purchase-memo";

export function PurchaseMemo({
  purchaseId,
  editingId,
  onEditingChange,
}: {
  purchaseId: string;
  editingId: string | null;
  onEditingChange: (id: string | null) => void;
}) {
  const [open, setOpen] = useState(false);
  const openRef = useRef(false);
  const trigger = useRef<HTMLButtonElement>(null);
  const title = useRef<HTMLHeadingElement>(null);
  const editingHint = useId();
  const editing = editingId === editingKey;
  const queryClient = useQueryClient();
  const queryKey = ["ledger-purchase-memo", purchaseId] as const;
  const memo = useQuery({
    queryKey,
    queryFn: ({ signal }) => readPurchaseMemo(purchaseId, signal),
    gcTime: 0,
    retry: false,
  });
  useEffect(
    () => () => {
      openRef.current = false;
    },
    [],
  );
  return (
    <Dialog.Root
      open={open}
      disablePointerDismissal={editing}
      onOpenChange={(next) => {
        if (!next && editing) return;
        openRef.current = next;
        setOpen(next);
      }}
    >
      <Dialog.Trigger ref={trigger} type="button" className={`text-button ${styles.trigger}`}>
        <NotebookPen size={16} aria-hidden="true" />
        会計メモ
        {memo.data?.text && <span>あり</span>}
      </Dialog.Trigger>
      <Dialog.Portal>
        <Dialog.Backdrop className="dialog-backdrop" />
        <Dialog.Popup
          className={`dialog-popup ${styles.popup}`}
          initialFocus={title}
          finalFocus={trigger}
        >
          <header className={styles.dialogHeader}>
            <Dialog.Title ref={title} tabIndex={-1}>
              会計メモ
            </Dialog.Title>
            <Dialog.Close
              className="icon-button"
              aria-label="閉じる"
              disabled={editing}
              aria-describedby={editing ? editingHint : undefined}
            >
              <X size={18} aria-hidden="true" />
            </Dialog.Close>
          </header>
          {editing && (
            <small id={editingHint}>編集を保存するか、キャンセルすると閉じられます。</small>
          )}
          {open &&
            (memo.data ? (
              <EvidenceMemoEditor
                label="会計メモ"
                memo={memo.data}
                allowEmpty
                editLabel={memo.data.text ? "会計メモを編集" : "会計メモを書く"}
                saveLabel="会計メモを保存"
                editing={editing}
                disabled={editingId !== null && !editing}
                onEditingChange={(active) => {
                  if (openRef.current) onEditingChange(active ? editingKey : null);
                }}
                onSaved={async (updated) => {
                  queryClient.setQueryData(queryKey, updated);
                }}
                readLatest={() => readPurchaseMemo(purchaseId)}
                write={(input) => updatePurchaseMemo(purchaseId, input)}
              >
                {memo.data.text ? (
                  <p className={styles.memoText}>{memo.data.text}</p>
                ) : (
                  !memo.data.editable && <p>メモはありません。</p>
                )}
              </EvidenceMemoEditor>
            ) : memo.isError ? (
              <>
                <InlineError message="会計メモを取得できませんでした。" />
                <button className="text-button" type="button" onClick={() => void memo.refetch()}>
                  再試行
                </button>
              </>
            ) : (
              <output>会計メモを読み込み中…</output>
            ))}
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
