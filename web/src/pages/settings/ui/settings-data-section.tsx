import { Link } from "@tanstack/react-router";
import { Download } from "lucide-react";
import { useRef, useState } from "react";

import { errorMessage } from "../../../shared/lib";
import { ConfirmDialog } from "../../../shared/ui/confirm-dialog";
import { deleteHousehold } from "../api/household-members";

import styles from "./settings-page.module.css";

type ExportFormat = "csv" | "json";

export function SettingsDataSection({
  householdId,
  isOwner,
  onDeleted,
  onNotice,
}: {
  householdId: string;
  isOwner: boolean;
  onDeleted: () => void;
  onNotice: (message: string, kind: "error") => void;
}) {
  const [confirmOpen, setConfirmOpen] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const pending = useRef(false);

  if (!isOwner) return <p className="panel">書き出しと削除はオーナーのみ利用できます。</p>;

  async function remove() {
    if (pending.current) return;
    pending.current = true;
    setDeleting(true);
    try {
      await deleteHousehold({ householdId });
      setConfirmOpen(false);
      onDeleted();
    } catch (error) {
      onNotice(errorMessage(error), "error");
    } finally {
      pending.current = false;
      setDeleting(false);
    }
  }

  const exportButtons = (["csv", "json"] satisfies ExportFormat[]).map((format) => (
    <a
      className="button button-soft"
      href={`/exports/households/${encodeURIComponent(householdId)}?format=${format}`}
      download
      key={format}
    >
      <Download size={16} aria-hidden="true" />
      {`${format.toUpperCase()}を書き出す`}
    </a>
  ));

  return (
    <>
      <section className={`panel ${styles.settingsSection}`} aria-labelledby="export-heading">
        <div className={`panel-heading ${styles.panelHeading}`}>
          <h2 id="export-heading">書き出し</h2>
        </div>
        <div className={styles.exportActions}>{exportButtons}</div>
      </section>
      <section className={`panel ${styles.settingsSection}`} aria-labelledby="delete-heading">
        <div className={`panel-heading ${styles.panelHeading}`}>
          <h2 id="delete-heading">削除</h2>
        </div>
        <div className={styles.deleteActions}>
          <button
            type="button"
            className="button button-danger-outline"
            onClick={() => setConfirmOpen(true)}
            disabled={deleting}
          >
            家計簿を削除
          </button>
        </div>
      </section>
      <ConfirmDialog
        open={confirmOpen}
        onOpenChange={(open) => {
          if (!pending.current) setConfirmOpen(open);
        }}
        title="家計簿を削除しますか？"
        description="削除すると元に戻せません。必要なデータは先に書き出してください。レシートやPDFの原本は書き出しに含まれません。"
        confirmLabel={deleting ? "削除中…" : "削除する"}
        tone="danger"
        cancelDisabled={deleting}
        confirmDisabled={deleting}
        onConfirm={() => void remove()}
      >
        <div className={styles.dataActions}>
          {exportButtons}
          <Link
            className="button button-soft"
            to="/households/$householdId/review"
            params={{ householdId }}
            search={{ tab: "documents" }}
          >
            添付ファイルを開く
          </Link>
        </div>
      </ConfirmDialog>
    </>
  );
}
