import { Dialog } from "@base-ui/react/dialog";
import { Image as ImageIcon, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";

import type { PurchaseEvidence } from "../api/purchase-evidence";

import styles from "./purchase-evidence.module.css";

type ImageDocument = {
  entry: PurchaseEvidence;
  entries: readonly PurchaseEvidence[];
};

const previewTypes = new Set(["image/jpeg", "image/png", "image/webp"]);

export function isReceiptImage(entry: PurchaseEvidence) {
  return !entry.inline && previewTypes.has(entry.mimeType.split(";")[0]?.toLowerCase() ?? "");
}

export function ReceiptImages({
  images,
  itemNames,
  highlightedItemId,
  onHighlightItem,
}: {
  images: readonly ImageDocument[];
  itemNames: ReadonlyMap<string, string>;
  highlightedItemId: string | null;
  onHighlightItem: (itemId: string | null) => void;
}) {
  const [open, setOpen] = useState(false);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const title = useRef<HTMLHeadingElement>(null);
  const previewTitle = useRef<HTMLHeadingElement>(null);
  const selected = images.find(({ entry }) => entry.documentId === selectedId);
  const label = images.every(({ entry }) => entry.sourceKind === "receipt")
    ? "レシート画像"
    : "添付画像";
  const fileName = (image: ImageDocument, index: number) =>
    image.entry.filename || `画像 ${index + 1}`;

  useEffect(() => {
    if (!open) return;
    const heading = selectedId === null ? title.current : (previewTitle.current ?? title.current);
    heading?.focus({ preventScroll: true });
  }, [open, selectedId]);

  if (images.length === 0) return null;
  const imageTitle = selected ? fileName(selected, images.indexOf(selected)) : "";
  const contentUrl = selected
    ? `/documents/${encodeURIComponent(selected.entry.documentId)}/content`
    : "";
  return (
    <Dialog.Root
      open={open}
      onOpenChange={(active) => {
        if (active)
          setSelectedId(images.length === 1 ? (images[0]?.entry.documentId ?? null) : null);
        setOpen(active);
      }}
    >
      <Dialog.Trigger ref={trigger} type="button" className={`text-button ${styles.trigger}`}>
        <ImageIcon size={16} aria-hidden="true" />
        {label}
        {images.length > 1 && <span>{images.length}枚</span>}
      </Dialog.Trigger>
      <Dialog.Portal>
        <Dialog.Backdrop className="dialog-backdrop" />
        <Dialog.Popup
          className={`dialog-popup ${styles.imagePopup}`}
          initialFocus={title}
          finalFocus={trigger}
        >
          <header className={styles.dialogHeader}>
            <Dialog.Title ref={title} tabIndex={-1}>
              {label}
            </Dialog.Title>
            <Dialog.Close className="icon-button" aria-label="閉じる">
              <X size={18} aria-hidden="true" />
            </Dialog.Close>
          </header>
          {open &&
            (selected ? (
              <div className={styles.imagePreview}>
                <div className={styles.imageActions}>
                  {images.length > 1 && (
                    <button
                      className="text-button"
                      type="button"
                      onClick={() => setSelectedId(null)}
                    >
                      画像を選び直す
                    </button>
                  )}
                  <a className="text-button" href={contentUrl} download={imageTitle}>
                    ダウンロード
                  </a>
                </div>
                <h3 ref={previewTitle} tabIndex={-1}>
                  {imageTitle}
                </h3>
                <div className="evidence-image-stage">
                  <img src={contentUrl} alt={imageTitle} />
                  {selected.entries.map(({ itemId, region }) =>
                    itemId && region ? (
                      <button
                        type="button"
                        className={`evidence-region ${highlightedItemId === itemId ? "evidence-region-selected" : ""}`}
                        key={`${itemId}-${region.page}-${region.top}-${region.left}`}
                        style={{
                          top: `${region.top * 100}%`,
                          left: `${region.left * 100}%`,
                          width: `${(region.right - region.left) * 100}%`,
                          height: `${(region.bottom - region.top) * 100}%`,
                        }}
                        aria-label={`${itemNames.get(itemId) ?? "品目"}の位置`}
                        onClick={() => {
                          onHighlightItem(itemId);
                          setOpen(false);
                        }}
                      />
                    ) : null,
                  )}
                </div>
              </div>
            ) : (
              <ul className={styles.imageChoices}>
                {images.map((image, index) => (
                  <li key={image.entry.documentId}>
                    <button
                      className="text-button"
                      type="button"
                      onClick={() => setSelectedId(image.entry.documentId)}
                    >
                      <ImageIcon size={16} aria-hidden="true" />
                      {fileName(image, index)}
                    </button>
                  </li>
                ))}
              </ul>
            ))}
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
