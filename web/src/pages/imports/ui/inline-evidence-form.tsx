import { Dialog } from "@base-ui/react/dialog";
import { FileText } from "lucide-react";
import { useRef, useState, type SubmitEvent } from "react";

import { errorMessage } from "../../../shared/lib/errors";
import { InlineError } from "../../../shared/ui";
import { registerInlineDocument, type InlineEvidence } from "../api/stored-documents";
import { documentSourceKinds, sourceKindLabel } from "../model/documents";

type Kind = InlineEvidence["kind"];

export function InlineEvidenceForm({
  householdId,
  initialSourceKind,
  disabled,
  onRegistered,
}: {
  householdId: string;
  initialSourceKind: string;
  disabled: boolean;
  onRegistered: (result: { id: string; duplicate: boolean }) => Promise<void>;
}) {
  const [open, setOpen] = useState(false);
  const [kind, setKind] = useState<Kind>("text");
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  const saving = useRef(false);
  const title = useRef<HTMLHeadingElement>(null);

  async function submit(event: SubmitEvent<HTMLFormElement>) {
    event.preventDefault();
    if (saving.current) return;
    const fields = new FormData(event.currentTarget);
    const value = (field: string) => {
      const data = fields.get(field);
      return typeof data === "string" ? data.trim() : "";
    };
    const evidence: InlineEvidence =
      kind === "url"
        ? { kind, url: value("url") }
        : kind === "external_reference"
          ? { kind, source: value("source"), reference: value("reference") }
          : { kind, text: value("text") };
    setError("");
    saving.current = true;
    setPending(true);
    try {
      const result = await registerInlineDocument(
        householdId,
        value("sourceKind"),
        value("title"),
        evidence,
      );
      await onRegistered(result);
      setOpen(false);
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      saving.current = false;
      setPending(false);
    }
  }

  return (
    <Dialog.Root
      open={open}
      disablePointerDismissal={pending}
      onOpenChange={(next) => {
        if (saving.current) return;
        setOpen(next);
        if (next) {
          setKind("text");
          setError("");
        }
      }}
    >
      <Dialog.Trigger type="button" className="button button-soft" disabled={disabled}>
        <FileText size={16} aria-hidden="true" /> メモ・リンクを追加
      </Dialog.Trigger>
      <Dialog.Portal>
        <Dialog.Backdrop className="dialog-backdrop" />
        <Dialog.Popup className="panel dialog-popup" initialFocus={title}>
          <div className="dialog-header">
            <Dialog.Title ref={title} tabIndex={-1}>
              メモ・リンクを追加
            </Dialog.Title>
          </div>
          {open && (
            <form className="inline-evidence-form" onSubmit={submit}>
              <label>
                形式
                <select
                  value={kind}
                  disabled={pending}
                  onChange={(event) => {
                    const next = event.target.value;
                    if (
                      next === "text" ||
                      next === "url" ||
                      next === "external_reference" ||
                      next === "personal_statement"
                    ) {
                      setKind(next);
                    }
                  }}
                >
                  <option value="text">メモ</option>
                  <option value="url">リンク</option>
                  <option value="external_reference">外部参照</option>
                  <option value="personal_statement">本人の申告</option>
                </select>
              </label>
              <label>
                種別
                <select
                  name="sourceKind"
                  defaultValue={initialSourceKind || "receipt"}
                  disabled={pending}
                >
                  {documentSourceKinds.map((source) => (
                    <option key={source} value={source}>
                      {sourceKindLabel(source)}
                    </option>
                  ))}
                </select>
              </label>
              <label>
                タイトル(任意)
                <input name="title" maxLength={240} readOnly={pending} />
              </label>
              {kind === "url" ? (
                <label>
                  URL
                  <input name="url" type="url" required maxLength={2048} readOnly={pending} />
                </label>
              ) : kind === "external_reference" ? (
                <>
                  <label>
                    参照元
                    <input name="source" required maxLength={120} readOnly={pending} />
                  </label>
                  <label>
                    参照番号・識別子
                    <input name="reference" required maxLength={500} readOnly={pending} />
                  </label>
                </>
              ) : (
                <label key={kind}>
                  {kind === "personal_statement" ? "申告内容" : "メモ"}
                  <textarea
                    name="text"
                    required
                    rows={5}
                    maxLength={kind === "personal_statement" ? 4000 : 16000}
                    readOnly={pending}
                  />
                </label>
              )}
              {error && <InlineError message={error} />}
              <div className="confirm-dialog-actions">
                <Dialog.Close type="button" className="button button-soft" disabled={pending}>
                  キャンセル
                </Dialog.Close>
                <button type="submit" className="button button-primary" disabled={pending}>
                  {pending ? "登録中…" : "登録する"}
                </button>
              </div>
            </form>
          )}
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
