import { useInfiniteQuery, useQuery, useQueryClient } from "@tanstack/react-query";
import { ArrowLeft, Camera, ChevronDown, FileText, Upload } from "lucide-react";
import { useEffect, useId, useRef, useState, type SubmitEvent } from "react";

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

const dateLabel = new Intl.DateTimeFormat("ja-JP", {
  dateStyle: "medium",
  timeZone: "Asia/Tokyo",
});
const noFilters: DocumentFilters = { store: "", from: "", to: "", sourceKind: "", confirmed: "" };

function documentDate(date: string) {
  const value = new Date(date);
  return Number.isNaN(value.getTime()) ? null : dateLabel.format(value);
}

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
  const listHeading = useRef<HTMLHeadingElement>(null);
  const detailBack = useRef<HTMLButtonElement>(null);
  const filterToggle = useRef<HTMLElement>(null);
  const filterErrorId = useId();
  const listTrigger = useRef<HTMLButtonElement | null>(null);
  const uploadInProgress = useRef(false);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [confirmDeleteId, setConfirmDeleteId] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [sourceKind, setSourceKind] = useState("");
  const [progress, setProgress] = useState<{ current: number; total: number } | null>(null);
  const [filterError, setFilterError] = useState("");
  const [imageFailed, setImageFailed] = useState(false);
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
  const resetFilters = () => {
    setFilterError("");
    onApplyDocumentFilters(noFilters);
    filterToggle.current?.focus();
  };

  function selectDocument(id: string, trigger?: HTMLButtonElement) {
    if (trigger) listTrigger.current = trigger;
    setImageFailed(false);
    setSelectedId(id);
    requestAnimationFrame(() => detailBack.current?.focus());
  }

  function returnToList(preferTrigger = true) {
    const hadBackButton = Boolean(detailBack.current?.getClientRects().length);
    setSelectedId(null);
    if (hadBackButton || !preferTrigger) {
      requestAnimationFrame(() => {
        const target =
          preferTrigger && listTrigger.current?.isConnected
            ? listTrigger.current
            : listHeading.current;
        target?.focus();
        listTrigger.current = null;
      });
    }
  }

  // iOS Safariはユーザー操作の同期呼び出し以外でファイル選択を開けないため、自動クリックせず操作可能なボタンを表示する。
  useEffect(() => {
    if (captureRequested) captureButton.current?.focus();
  }, [captureRequested]);

  async function upload(list: File[]) {
    if (uploadInProgress.current || pending || !list.length) return;
    uploadInProgress.current = true;
    setPending(true);
    setError("");
    setNotice("");
    let duplicates = 0;
    let added = 0;
    let lastId: string | null = null;
    const failures: string[] = [];
    try {
      for (const [index, file] of list.entries()) {
        setProgress({ current: index + 1, total: list.length });
        try {
          if (!isSupportedFile(file)) throw new Error("対応していないファイル形式です");
          const result = await uploadStoredDocument(
            householdId,
            file,
            sourceKind || defaultUploadSourceKind(file),
          );
          lastId = result.id;
          if (result.duplicate) duplicates += 1;
          else added += 1;
        } catch (cause) {
          failures.push(`${file.name}: ${errorMessage(cause)}`);
        }
      }
      if (added || duplicates) {
        await client.invalidateQueries({ queryKey: listKey });
        setNotice(
          [added ? `${added}件登録しました` : "", duplicates ? `${duplicates}件は登録済みです` : ""]
            .filter(Boolean)
            .join("。"),
        );
      }
      if (lastId && list.length === 1 && failures.length === 0) selectDocument(lastId);
      setError(failures.join("\n"));
    } finally {
      setProgress(null);
      setPending(false);
      uploadInProgress.current = false;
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
      returnToList(false);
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
      return typeof input === "string" ? input.trim() : "";
    };
    const from = value("from");
    const to = value("to");
    if (from && to && from > to) {
      setFilterError("終了日を開始日以降にしてください。");
      event.currentTarget.querySelector<HTMLInputElement>('[name="to"]')?.focus();
      return;
    }
    setFilterError("");
    onApplyDocumentFilters({
      store: value("store"),
      from,
      to,
      sourceKind: value("sourceKind"),
      confirmed: value("confirmed"),
    });
    filterToggle.current?.focus();
  }

  const documents = records.data?.pages.flatMap((page) => page.documents) ?? [];
  const filterCount = Object.values(documentFilters).filter(Boolean).length;
  const hasActiveFilters = filterCount > 0;
  const [filtersOpen, setFiltersOpen] = useState(hasActiveFilters);
  return (
    <section className="evidence-library" data-show-detail={selectedId !== null}>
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
              selectDocument(id);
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
          {!captureRequested && (
            <button
              className="button button-soft"
              type="button"
              disabled={pending}
              onClick={() => camera.current?.click()}
            >
              <Camera size={16} aria-hidden="true" /> 撮影
            </button>
          )}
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
          <p>レシートを撮影</p>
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
      {error && (
        <div className="evidence-feedback">
          <InlineError message={error} />
        </div>
      )}
      <output className="evidence-feedback" hidden={!notice && !pending}>
        {progress
          ? `添付を登録中 ${progress.current}/${progress.total}`
          : pending
            ? "処理中…"
            : notice}
      </output>
      <details
        className="panel evidence-filters-panel"
        open={filtersOpen}
        onToggle={(event) => setFiltersOpen(event.currentTarget.open)}
      >
        <summary ref={filterToggle} className="evidence-filter-toggle">
          絞り込み
          {hasActiveFilters && <span className="evidence-filter-count">{filterCount}件</span>}
          <ChevronDown size={16} aria-hidden="true" />
        </summary>
        <form
          className="evidence-library-filters"
          key={JSON.stringify(documentFilters)}
          onChange={() => {
            if (filterError) setFilterError("");
          }}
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
            <input
              type="date"
              name="to"
              defaultValue={documentFilters.to}
              aria-invalid={Boolean(filterError)}
              aria-describedby={filterError ? filterErrorId : undefined}
            />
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
          {filterError && (
            <div id={filterErrorId}>
              <InlineError message={filterError} />
            </div>
          )}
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
      <div className="evidence-library-grid" data-show-detail={selectedId !== null}>
        <section
          className="evidence-library-results"
          aria-label="添付一覧"
          aria-busy={records.isFetching}
        >
          <h2 ref={listHeading} className="sr-only" tabIndex={-1}>
            添付一覧
          </h2>
          {records.error && !documents.length ? (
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
                    onClick={(event) => selectDocument(document.id, event.currentTarget)}
                  >
                    <FileText size={18} aria-hidden="true" />
                    <span>
                      <strong>{document.title}</strong>
                      <small>
                        {sourceKindLabel(document.sourceKind)} ·{" "}
                        {document.isConfirmed ? "確認済み" : "未確認"}
                      </small>
                      <small>{documentDate(document.createdAt)}</small>
                      {document.title !== document.name && <small>{document.name}</small>}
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
          {records.isFetchNextPageError && (
            <InlineError message="続きの添付を読み込めませんでした。" />
          )}
          {records.hasNextPage && (
            <button
              className="button button-soft"
              type="button"
              disabled={records.isFetchingNextPage}
              onClick={() => void records.fetchNextPage()}
            >
              {records.isFetchingNextPage
                ? "読み込み中…"
                : records.isFetchNextPageError
                  ? "再試行"
                  : "さらに表示"}
            </button>
          )}
        </section>
        <section aria-label="添付の詳細" className="evidence-library-detail">
          {!selectedId && (
            <div className="panel empty-state">
              <p style={{ margin: 0 }}>添付を選択すると詳細が表示されます</p>
            </div>
          )}
          {selectedId && (
            <button
              ref={detailBack}
              className="text-button evidence-detail-back"
              type="button"
              onClick={() => returnToList()}
            >
              <ArrowLeft size={16} aria-hidden="true" /> 添付一覧に戻る
            </button>
          )}
          {selected.error && (
            <>
              <InlineError message={errorMessage(selected.error)} />
              <button className="text-button" type="button" onClick={() => void selected.refetch()}>
                再試行
              </button>
            </>
          )}
          {selectedId && selected.isPending && <output>添付を開いています…</output>}
          {active && (
            <>
              <header className="evidence-detail-heading">
                <h2>{active.title}</h2>
                <p>
                  {sourceKindLabel(active.sourceKind)} ·{" "}
                  {active.isConfirmed ? "確認済み" : "未確認"}
                </p>
                {documentDate(active.createdAt) && <p>登録日 {documentDate(active.createdAt)}</p>}
              </header>
              {active.mimeType.startsWith("image/") &&
                (imageFailed ? (
                  <InlineError message="画像を表示できませんでした。ダウンロードして確認してください。" />
                ) : (
                  <a
                    href={storedDocumentContentUrl(active.id)}
                    target="_blank"
                    rel="noreferrer"
                    aria-label="画像を別のタブで開く"
                  >
                    <img
                      src={storedDocumentContentUrl(active.id)}
                      alt={active.name}
                      onError={() => setImageFailed(true)}
                    />
                  </a>
                ))}
              {active.mimeType === "text/plain" && <InlineEvidenceContent documentId={active.id} />}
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
                    onClick={() => {
                      if (active.attachmentParent) selectDocument(active.attachmentParent.id);
                    }}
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
                    onClick={() => selectDocument(attachment.id)}
                  >
                    {attachment.name}
                  </button>
                </p>
              ))}
              {active.mimeType === "application/pdf" && (
                <p>
                  <a href={storedDocumentContentUrl(active.id)} target="_blank" rel="noreferrer">
                    PDFを別のタブで開く
                  </a>
                </p>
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
