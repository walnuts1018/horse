import { useInfiniteQuery, useQuery, useQueryClient } from "@tanstack/react-query";
import { Camera, ChevronDown, FileText, Upload } from "lucide-react";
import { useEffect, useRef, useState, type SubmitEvent } from "react";

import { ObservationImportDialog } from "../../../features/observation-import";
import { errorMessage } from "../../../shared/lib/errors";
import { ConfirmDialog, InlineError } from "../../../shared/ui";
import {
  deleteStoredDocument,
  readInlineDocument,
  readStoredDocument,
  readStoredDocuments,
  storedDocumentContentUrl,
  uploadStoredDocument,
} from "../api/stored-documents";
import {
  defaultUploadSourceKind,
  documentSourceKinds,
  isSupportedFile,
  sourceKindLabel,
  type DocumentFilters,
} from "../model/documents";
import { AttachEvidenceForm } from "./attach-evidence-form";
import { BulkEvidenceMemos } from "./bulk-evidence-memos";
import { DocumentMetadataEditor } from "./document-metadata-editor";
import { InlineEvidenceForm } from "./inline-evidence-form";

import "./evidence-library.css";

export function EvidenceLibrary({
  householdId,
  documentFilters,
  captureRequested,
  onCaptureHandled,
  onApplyDocumentFilters,
  onObservationRegistered,
  embedded = false,
}: {
  householdId: string;
  documentFilters: DocumentFilters;
  captureRequested: boolean;
  onCaptureHandled: () => void;
  onApplyDocumentFilters: (filters: DocumentFilters) => void;
  onObservationRegistered?: () => void;
  embedded?: boolean;
}) {
  const files = useRef<HTMLInputElement>(null);
  const camera = useRef<HTMLInputElement>(null);
  const captureButton = useRef<HTMLButtonElement>(null);
  const client = useQueryClient();
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [confirmDeleteId, setConfirmDeleteId] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [sourceKind, setSourceKind] = useState("");
  const listKey = ["stored-documents", householdId];
  const records = useInfiniteQuery({
    queryKey: [...listKey, documentFilters],
    initialPageParam: undefined as string | undefined,
    queryFn: ({ pageParam, signal }) =>
      readStoredDocuments(householdId, documentFilters, pageParam, signal),
    getNextPageParam: (page) => page.nextCursor,
  });
  const selected = useQuery({
    queryKey: ["stored-document", householdId, selectedId],
    queryFn: ({ signal }) => {
      if (!selectedId) throw new Error("添付が選択されていません");
      return readStoredDocument(selectedId, signal);
    },
    enabled: selectedId !== null,
  });
  const active = selected.data?.householdId === householdId ? selected.data : undefined;
  const resetFilters = () =>
    onApplyDocumentFilters({ store: "", from: "", to: "", sourceKind: "", confirmed: "" });

  // iOS Safariはユーザー操作の同期呼び出し以外でファイル選択を開けないため、自動クリックせず操作可能なボタンを表示する。
  useEffect(() => {
    if (captureRequested) captureButton.current?.focus();
  }, [captureRequested]);

  async function upload(list: File[]) {
    if (pending || !list.length) return;
    setPending(true);
    setError("");
    setNotice("");
    let duplicates = 0;
    let added = 0;
    try {
      for (const file of list) {
        if (!isSupportedFile(file)) throw new Error("対応していないファイル形式です");
        const result = await uploadStoredDocument(
          householdId,
          file,
          sourceKind || defaultUploadSourceKind(file),
        );
        setSelectedId(result.id);
        if (result.duplicate) duplicates += 1;
        else added += 1;
      }
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      if (added || duplicates) {
        await client.invalidateQueries({ queryKey: listKey });
        setNotice(
          [added ? `${added}件登録しました` : "", duplicates ? `${duplicates}件は登録済みです` : ""]
            .filter(Boolean)
            .join("。"),
        );
      }
      setPending(false);
    }
  }

  async function remove(id: string) {
    if (pending) return;
    setConfirmDeleteId(null);
    setPending(true);
    setError("");
    setNotice("");
    try {
      await deleteStoredDocument(id);
      setSelectedId(null);
      await client.invalidateQueries({ queryKey: listKey });
      setNotice("添付を削除しました");
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      setPending(false);
    }
  }

  function applyFilters(event: SubmitEvent<HTMLFormElement>) {
    event.preventDefault();
    const fields = new FormData(event.currentTarget);
    const value = (key: keyof DocumentFilters) => {
      const input = fields.get(key);
      return typeof input === "string" ? input : "";
    };
    onApplyDocumentFilters({
      store: value("store"),
      from: value("from"),
      to: value("to"),
      sourceKind: value("sourceKind"),
      confirmed: value("confirmed"),
    });
  }

  const documents = records.data?.pages.flatMap((page) => page.documents) ?? [];
  const hasActiveFilters = Boolean(
    documentFilters.store ||
    documentFilters.from ||
    documentFilters.to ||
    documentFilters.sourceKind ||
    documentFilters.confirmed,
  );
  const [filtersOpen, setFiltersOpen] = useState(hasActiveFilters);
  return (
    <section className="evidence-library">
      <header className="page-heading">
        {!embedded && <h1>添付</h1>}
        <div className="evidence-library-actions">
          <label className="evidence-upload-source">
            <span>登録時の種別</span>
            <span className="evidence-upload-source-control">
              <select
                value={sourceKind}
                disabled={pending}
                onChange={(event) => setSourceKind(event.target.value)}
              >
                <option value="">ファイルの種類に合わせる</option>
                {documentSourceKinds.map((kind) => (
                  <option key={kind} value={kind}>
                    {sourceKindLabel(kind)}
                  </option>
                ))}
              </select>
              <ChevronDown size={16} aria-hidden="true" />
            </span>
          </label>
          <InlineEvidenceForm
            householdId={householdId}
            initialSourceKind={sourceKind}
            disabled={pending}
            onRegistered={async ({ id, duplicate }) => {
              setError("");
              setSelectedId(id);
              setNotice(duplicate ? "登録済みの添付を開きました" : "添付を登録しました");
              await client.invalidateQueries({ queryKey: listKey });
            }}
          />
          <BulkEvidenceMemos
            householdId={householdId}
            disabled={pending}
            onSaved={(count) => {
              setNotice(`${count}件のメモを保存しました`);
              void client.invalidateQueries({ queryKey: ["purchase-evidence"] });
            }}
          />
          <button
            className="button button-soft"
            type="button"
            disabled={pending}
            onClick={() => camera.current?.click()}
          >
            <Camera size={16} aria-hidden="true" /> 撮影
          </button>
          <button
            className="button button-primary"
            type="button"
            disabled={pending}
            onClick={() => files.current?.click()}
          >
            <Upload size={16} aria-hidden="true" /> 添付を登録
          </button>
        </div>
        <input
          ref={files}
          type="file"
          hidden
          multiple
          accept="image/jpeg,image/png,image/webp,application/pdf,.csv,.eml"
          onChange={(event) => {
            const list = [...(event.currentTarget.files ?? [])];
            event.currentTarget.value = "";
            void upload(list);
          }}
        />
        <input
          ref={camera}
          type="file"
          accept="image/*"
          capture="environment"
          hidden
          onChange={(event) => {
            const photo = event.currentTarget.files?.[0];
            event.currentTarget.value = "";
            if (photo) void upload([photo]);
          }}
        />
      </header>
      {captureRequested && (
        <output className="capture-request-banner">
          <p>カメラで証憑を撮影できます。</p>
          <div className="evidence-library-actions">
            <button
              ref={captureButton}
              className="button button-primary"
              type="button"
              disabled={pending}
              onClick={() => {
                camera.current?.click();
                onCaptureHandled();
              }}
            >
              <Camera size={16} aria-hidden="true" /> 撮影する
            </button>
            <button className="text-button" type="button" onClick={onCaptureHandled}>
              閉じる
            </button>
          </div>
        </output>
      )}
      {error && <InlineError message={error} />}
      {(notice || pending) && <output>{pending ? "処理中…" : notice}</output>}
      <details
        className="panel evidence-filters-panel"
        open={filtersOpen}
        onToggle={(event) => setFiltersOpen(event.currentTarget.open)}
      >
        <summary>絞り込み</summary>
        <form
          className="evidence-library-filters"
          key={JSON.stringify(documentFilters)}
          onSubmit={applyFilters}
        >
          <label>
            ファイル名
            <input type="search" name="store" defaultValue={documentFilters.store} />
          </label>
          <label>
            登録日(開始)
            <input type="date" name="from" defaultValue={documentFilters.from} />
          </label>
          <label>
            登録日(終了)
            <input type="date" name="to" defaultValue={documentFilters.to} />
          </label>
          <label>
            種別
            <select name="sourceKind" defaultValue={documentFilters.sourceKind}>
              <option value="">すべて</option>
              {documentSourceKinds.map((kind) => (
                <option key={kind} value={kind}>
                  {sourceKindLabel(kind)}
                </option>
              ))}
            </select>
          </label>
          <label>
            確認
            <select name="confirmed" defaultValue={documentFilters.confirmed}>
              <option value="">すべて</option>
              <option value="true">確認済み</option>
              <option value="false">未確認</option>
            </select>
          </label>
          <div className="evidence-filter-actions">
            <button className="button button-soft" type="submit">
              絞り込む
            </button>
            {hasActiveFilters && (
              <button className="text-button" type="button" onClick={resetFilters}>
                条件を解除
              </button>
            )}
          </div>
        </form>
      </details>
      <div className="evidence-library-grid">
        <section aria-label="添付一覧">
          {records.error ? (
            <div className="settlement-load-error">
              <InlineError message={errorMessage(records.error)} />
              <button
                className="text-button"
                type="button"
                disabled={records.isFetching}
                onClick={() => void records.refetch()}
              >
                再試行
              </button>
            </div>
          ) : records.isPending ? (
            <output>読み込み中…</output>
          ) : documents.length ? (
            <ul className="evidence-library-list">
              {documents.map((document) => (
                <li key={document.id}>
                  <button
                    type="button"
                    aria-pressed={selectedId === document.id}
                    onClick={() => setSelectedId(document.id)}
                  >
                    <FileText size={18} />
                    <span>
                      <strong>{document.title}</strong>
                      <small>
                        {sourceKindLabel(document.sourceKind)} ·{" "}
                        {document.isConfirmed ? "確認済み" : "未確認"}
                      </small>
                    </span>
                  </button>
                </li>
              ))}
            </ul>
          ) : (
            <div className="panel empty-state">
              <p style={{ margin: 0 }}>
                {hasActiveFilters ? "条件に一致する添付はありません" : "登録された添付はありません"}
              </p>
              {hasActiveFilters ? (
                <button className="button button-soft" type="button" onClick={resetFilters}>
                  条件を解除
                </button>
              ) : (
                <button
                  className="button button-soft"
                  type="button"
                  disabled={pending}
                  onClick={() => files.current?.click()}
                >
                  <Upload size={16} aria-hidden="true" /> ファイルを選ぶ
                </button>
              )}
            </div>
          )}
          {records.hasNextPage && (
            <button
              className="button button-soft"
              type="button"
              disabled={records.isFetchingNextPage}
              onClick={() => void records.fetchNextPage()}
            >
              {records.isFetchingNextPage ? "読み込み中…" : "さらに表示"}
            </button>
          )}
        </section>
        <section aria-label="添付の詳細" className="evidence-library-detail">
          {!selectedId && (
            <div className="panel empty-state">
              <p style={{ margin: 0 }}>添付を選択すると詳細が表示されます</p>
            </div>
          )}
          {selected.error && <InlineError message={errorMessage(selected.error)} />}
          {selectedId && selected.isPending && <output>添付を開いています…</output>}
          {active && (
            <>
              <h2>{active.title}</h2>
              <p>
                {sourceKindLabel(active.sourceKind)} · {active.isConfirmed ? "確認済み" : "未確認"}
              </p>
              <div className="evidence-library-actions">
                {active.metadataRevision !== null && (
                  <DocumentMetadataEditor
                    key={active.id}
                    document={active}
                    onRefreshed={(current) => {
                      client.setQueryData(["stored-document", householdId, current.id], current);
                    }}
                    onSaved={async () => {
                      await Promise.all([
                        client.invalidateQueries({ queryKey: listKey }),
                        client.invalidateQueries({
                          queryKey: ["stored-document", householdId, active.id],
                        }),
                      ]);
                    }}
                  />
                )}
                <AttachEvidenceForm
                  key={active.id}
                  householdId={householdId}
                  document={active}
                  disabled={pending}
                  onLinked={async (duplicate) => {
                    setNotice(duplicate ? "選んだ会計に添付済みです" : "会計に添付しました");
                    await client.invalidateQueries({ queryKey: listKey });
                    await client.invalidateQueries({
                      queryKey: ["stored-document", householdId, active.id],
                    });
                  }}
                />
                <ObservationImportDialog
                  key={`observations-${active.id}`}
                  householdId={householdId}
                  document={active}
                  disabled={pending}
                  onRegistered={(registrationMessage) => {
                    setNotice(registrationMessage);
                    onObservationRegistered?.();
                  }}
                />
                <a
                  className="button button-soft"
                  href={storedDocumentContentUrl(active.id)}
                  download={active.name}
                >
                  ダウンロード
                </a>
                {!active.isConfirmed &&
                  !active.hasEvidence &&
                  !active.attachments.length &&
                  !active.attachmentParent && (
                    <button
                      className="button button-danger-outline"
                      type="button"
                      disabled={pending}
                      onClick={() => setConfirmDeleteId(active.id)}
                    >
                      削除
                    </button>
                  )}
              </div>
              {active.attachmentParent && (
                <p>
                  <button
                    className="text-button"
                    type="button"
                    onClick={() => setSelectedId(active.attachmentParent?.id ?? null)}
                  >
                    添付元を表示
                  </button>
                </p>
              )}
              {active.attachments.map((attachment) => (
                <p key={attachment.id}>
                  <button
                    className="text-button"
                    type="button"
                    onClick={() => setSelectedId(attachment.id)}
                  >
                    {attachment.name}
                  </button>
                </p>
              ))}
              {active.mimeType === "text/plain" && <InlineEvidenceContent documentId={active.id} />}
              {active.mimeType === "application/pdf" && (
                <p>
                  <a href={storedDocumentContentUrl(active.id)} target="_blank" rel="noreferrer">
                    PDFを別のタブで開く
                  </a>
                </p>
              )}
              {active.mimeType.startsWith("image/") && (
                <img src={storedDocumentContentUrl(active.id)} alt={active.name} />
              )}
            </>
          )}
        </section>
      </div>
      <ConfirmDialog
        open={confirmDeleteId !== null}
        onOpenChange={(open) => {
          if (!open) setConfirmDeleteId(null);
        }}
        title="添付を削除しますか？"
        description="この操作は取り消せません。"
        confirmLabel="削除する"
        tone="danger"
        confirmDisabled={pending}
        cancelDisabled={pending}
        onConfirm={() => {
          if (confirmDeleteId) void remove(confirmDeleteId);
        }}
      />
    </section>
  );
}

function InlineEvidenceContent({ documentId }: { documentId: string }) {
  const content = useQuery({
    queryKey: ["stored-document-inline-content", documentId],
    queryFn: ({ signal }) => readInlineDocument(documentId, signal),
    gcTime: 0,
    retry: false,
  });
  if (content.isPending) return <output>添付の内容を読み込み中…</output>;
  if (content.isError) {
    return (
      <>
        <InlineError message={errorMessage(content.error)} />
        <button className="text-button" type="button" onClick={() => void content.refetch()}>
          再試行
        </button>
      </>
    );
  }
  return <p className="evidence-inline-text">{content.data}</p>;
}
