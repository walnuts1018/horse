import { Dialog } from "@base-ui/react/dialog";
import { type ReactNode, type RefObject } from "react";

import styles from "./settings-page.module.css";

export function SettingsEditorDialog({
  title,
  description,
  initialFocus,
  finalFocus,
  pending,
  onDismiss,
  children,
}: {
  title: string;
  description?: ReactNode;
  initialFocus: RefObject<HTMLInputElement | HTMLSelectElement | null>;
  finalFocus: () => HTMLElement | null;
  pending: boolean;
  onDismiss: () => void;
  children: ReactNode;
}) {
  return (
    <Dialog.Root
      open
      disablePointerDismissal={pending}
      onOpenChange={(open) => {
        if (!open && !pending) onDismiss();
      }}
    >
      <Dialog.Portal>
        <Dialog.Backdrop className="dialog-backdrop" />
        <Dialog.Popup
          className="panel dialog-popup"
          initialFocus={initialFocus}
          finalFocus={finalFocus}
        >
          <div className="dialog-header">
            <Dialog.Title>{title}</Dialog.Title>
          </div>
          {description && (
            <Dialog.Description className={styles.editorDescription}>
              {description}
            </Dialog.Description>
          )}
          {children}
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
