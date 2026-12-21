import { Link } from "@tanstack/react-router";
import { Download, Trash2 } from "lucide-react";
import { useId, useRef, useState } from "react";

import { errorMessage } from "../../../shared/lib";
import { ConfirmDialog, InlineError } from "../../../shared/ui";
import { deleteHousehold } from "../api/household-members";

import styles from "./settings-page.module.css";

const exportFormats = [
  { format: "csv", description: "表計算で開く" },
  { format: "json", description: "データとして保存" },
] as const;

export function SettingsDataSection({
  householdId,
  householdName,
  isOwner,
  onDeleted,
}: {
  householdId: string;
  householdName: string;
  isOwner: boolean;
  onDeleted: () => void;
}) {
  const [confirmOpen, setConfirmOpen] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const [deleteError, setDeleteError] = useState("");
  const deleteButton = useRef<HTMLButtonElement>(null);
  const pending = useRef(false);
  const exportHeading = useId();
  const deleteHeading = useId();

  if (!isOwner) return <p className="panel">書き出しと削除はオーナーのみ利用できます。</p>;

  async function remove() {
    if (pending.current) return;
    pending.current = true;
    setDeleting(true);
    setDeleteError("");
    try {
      await deleteHousehold({ householdId });
      setConfirmOpen(false);
      onDeleted();
    } catch (error) {
      setDeleteError(errorMessage(error));
    } finally {
      pending.current = false;
      setDeleting(false);
    }
  }

  const exportButtons = (compact = false) =>
    exportFormats.map(({ format, description }) => (
      <a
        className={compact ? "button button-soft" : styles.exportChoice}
        href={`/exports/households/${encodeURIComponent(householdId)}?format=${format}`}
        download
        aria-label={format.toUpperCase() + "を書き出す"}
        key={format}
      >
        <Download size={16} aria-hidden="true" />
        <span>
          {format.toUpperCase()}
          {!compact && <small>{description}</small>}
        </span>
      </a>
    ));

  return (
    <>
      <div className={styles.dataSections}>
        <section className={`panel ${styles.settingsSection}`} aria-labelledby={exportHeading}>
          <div className={`panel-heading ${styles.panelHeading}`}>
            <h2 id={exportHeading}>書き出し</h2>
          </div>
          <div className={styles.exportActions}>{exportButtons()}</div>
          <p className={styles.settingsEmpty}>書き出しに添付ファイルは含まれません。</p>
        </section>
        <section
          className={`panel ${styles.settingsSection} ${styles.dataDelete}`}
          aria-labelledby={deleteHeading}
        >
          <h2 id={deleteHeading}>{householdName}</h2>
          <button
            ref={deleteButton}
            type="button"
            className="text-button"
            onClick={() => {
              setDeleteError("");
              setConfirmOpen(true);
            }}
            disabled={deleting}
          >
            <Trash2 size={16} aria-hidden="true" />
            家計簿を削除
          </button>
        </section>
      </div>
      <ConfirmDialog
        open={confirmOpen}
        onOpenChange={(open) => {
          if (!pending.current) setConfirmOpen(open);
        }}
        title="家計簿を削除しますか？"
        description={`「${householdName}」を削除します。この操作は元に戻せません。`}
        confirmLabel={deleting ? "削除中…" : "削除する"}
        tone="danger"
        cancelDisabled={deleting}
        confirmDisabled={deleting}
        finalFocus={() => deleteButton.current}
        onConfirm={() => void remove()}
      >
        {deleteError && <InlineError message={deleteError} />}
        <p className={styles.settingsEmpty}>書き出しには添付ファイルが含まれません。</p>
        <div className={styles.dataActions}>
          {exportButtons(true)}
          <Link
            className="button button-soft"
            to="/households/$householdId/review"
            params={{ householdId }}
            search={{ tab: "documents" }}
          >
            添付ファイルを確認
          </Link>
        </div>
      </ConfirmDialog>
    </>
  );
}
