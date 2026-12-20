import { Pencil } from "lucide-react";
import { useRef, useState } from "react";

import { errorMessage } from "../../../shared/lib/errors";
import { ConfirmDialog, InlineError } from "../../../shared/ui";
import {
  readStoredDocument,
  updateStoredDocumentMetadata,
  type StoredDocument,
} from "../api/stored-documents";
import { documentSourceKinds, sourceKindLabel } from "../model/documents";

export function DocumentMetadataEditor({
  document,
  onSaved,
  onRefreshed,
}: {
  document: StoredDocument;
  onSaved: () => Promise<void>;
  onRefreshed: (current: StoredDocument) => void;
}) {
  const trigger = useRef<HTMLButtonElement>(null);
  const [base, setBase] = useState<StoredDocument | null>(null);
  const [latest, setLatest] = useState<StoredDocument | null>(null);
  const [needsRefresh, setNeedsRefresh] = useState(false);
  const [title, setTitle] = useState("");
  const [sourceKind, setSourceKind] = useState("");
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  const titleChanged = base !== null && title.trim() !== base.title;
  const kindChanged = base?.sourceKindEditable && sourceKind !== base.sourceKind;
  const changed = titleChanged || kindChanged;

  function open() {
    setTitle(document.title);
    setSourceKind(document.sourceKind);
    setError("");
    setLatest(null);
    setNeedsRefresh(false);
    setBase(document);
  }

  async function loadLatest(id: string) {
    try {
      const current = await readStoredDocument(id);
      if (current.metadataRevision === null) throw new Error("最新版を読み込めませんでした。");
      setLatest(current);
      onRefreshed(current);
    } catch (reason) {
      setError(errorMessage(reason));
    }
  }

  function continueWithLatest() {
    if (!latest) return;
    if (!titleChanged) setTitle(latest.title);
    if (!kindChanged || !latest.sourceKindEditable) setSourceKind(latest.sourceKind);
    setError(
      kindChanged && !latest.sourceKindEditable
        ? "資料の種類は保存できなくなりました。表示名だけ保存できます。"
        : "",
    );
    setBase(latest);
    setLatest(null);
    setNeedsRefresh(false);
  }

  async function save() {
    if (!base || base.metadataRevision === null || saving || needsRefresh || !changed) return;
    setSaving(true);
    setError("");
    try {
      const updated = await updateStoredDocumentMetadata(base.id, {
        expected_revision: base.metadataRevision,
        ...(titleChanged ? { title: title.trim() } : {}),
        ...(kindChanged ? { source_kind: sourceKind } : {}),
      });
      if (!updated.ok) {
        setError(updated.message);
        if (updated.conflict) {
          setNeedsRefresh(true);
          await loadLatest(base.id);
        }
        return;
      }
      setBase(null);
      await onSaved();
    } catch (reason) {
      setError(errorMessage(reason));
    } finally {
      setSaving(false);
    }
  }

  return (
    <>
      <button className="button button-soft" type="button" ref={trigger} onClick={open}>
        <Pencil size={16} aria-hidden="true" />
        詳細を編集
      </button>
      <ConfirmDialog
        open={base !== null}
        onOpenChange={(value) => {
          if (!value && !saving) setBase(null);
        }}
        title="添付の詳細"
        description={base?.name}
        confirmLabel={saving ? "保存中…" : "保存"}
        confirmDisabled={!changed || saving || needsRefresh}
        cancelDisabled={saving}
        onConfirm={() => void save()}
        finalFocus={() => trigger.current}
      >
        {base && (
          <div>
            <label className="select-filter">
              <span>表示名</span>
              <input
                value={title}
                maxLength={240}
                onChange={(event) => setTitle(event.target.value)}
              />
            </label>
            {base.sourceKindEditable ? (
              <label className="select-filter">
                <span>資料の種類</span>
                <select value={sourceKind} onChange={(event) => setSourceKind(event.target.value)}>
                  {documentSourceKinds.map((kind) => (
                    <option value={kind} key={kind}>
                      {sourceKindLabel(kind)}
                    </option>
                  ))}
                </select>
              </label>
            ) : (
              <p>資料の種類：{sourceKindLabel(base.sourceKind)}（変更不可）</p>
            )}
          </div>
        )}
        {error && <InlineError message={error} />}
        {latest && (
          <section aria-label="現在の添付の詳細">
            <p>現在の表示名：{latest.title}</p>
            <p>現在の種類：{sourceKindLabel(latest.sourceKind)}</p>
            <button
              className="button button-soft"
              type="button"
              onClick={continueWithLatest}
              disabled={saving}
            >
              最新版から編集を続ける
            </button>
          </section>
        )}
        {base && needsRefresh && !latest && !saving && (
          <button
            className="button button-soft"
            type="button"
            onClick={() => {
              setSaving(true);
              void loadLatest(base.id).finally(() => setSaving(false));
            }}
          >
            最新版を読み込む
          </button>
        )}
      </ConfirmDialog>
    </>
  );
}
