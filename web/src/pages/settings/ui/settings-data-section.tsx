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

const attachmentNotice = "書き出しに添付ファイルは含まれません。";

function HouseholdExportLinks({
  householdId,
  compact = false,
}: {
  householdId: string;
  compact?: boolean;
}) {
  return exportFormats.map(({ format, description }) => (
    <a
      className={compact ? "button button-soft" : styles.exportChoice}
      href={`/exports/households/${encodeURIComponent(householdId)}?format=${format}`}
      download
      aria-label={`${format.toUpperCase()}を書き出す`}
      key={format}
    >
      <Download size={16} aria-hidden="true" />
      <span>
        {format.toUpperCase()}
        {!compact && <small>{description}</small>}
      </span>
    </a>
  ));
}

export function SettingsExportSection({ householdId }: { householdId: string }) {
  const headingId = useId();

  return (
    <section className={`panel ${styles.settingsSection}`} aria-labelledby={headingId}>
      <div className={`panel-heading ${styles.panelHeading}`}>
        <h2 id={headingId}>データの書き出し</h2>
      </div>
      <div className={styles.exportActions}>
        <HouseholdExportLinks householdId={householdId} />
      </div>
      <p className={styles.settingsEmpty}>{attachmentNotice}</p>
    </section>
  );
}

export function SettingsDeleteSection({
  householdId,
  householdName,
  onDeleted,
}: {
  householdId: string;
  householdName: string;
  onDeleted: () => void;
}) {
  const [confirmOpen, setConfirmOpen] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const [deleteError, setDeleteError] = useState("");
  const deleteButton = useRef<HTMLButtonElement>(null);
  const pending = useRef(false);
  const headingId = useId();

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

  return (
    <>
      <section className={`panel ${styles.settingsSection}`} aria-labelledby={headingId}>
        <div className={`panel-heading ${styles.panelHeading}`}>
          <h2 id={headingId}>家計簿の削除</h2>
        </div>
        <div className={styles.dataDelete}>
          <p className={styles.settingsEmpty}>{householdName}</p>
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
        </div>
      </section>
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
        <p className={styles.settingsEmpty}>{attachmentNotice}</p>
        <div className={styles.dataActions}>
          <HouseholdExportLinks householdId={householdId} compact />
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
