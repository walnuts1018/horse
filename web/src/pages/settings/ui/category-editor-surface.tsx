import { useId, type ReactNode, type RefObject } from "react";

import { EditSurface } from "../../../shared/ui";

import styles from "./settings-page.module.css";

export function CategoryEditorSurface({
  title,
  description,
  initialFocus,
  finalFocus,
  pending,
  onDismiss,
  children,
}: {
  title: string;
  description?: string;
  initialFocus?: RefObject<HTMLElement | null>;
  finalFocus: () => HTMLElement | null;
  pending: boolean;
  onDismiss: () => void;
  children: ReactNode;
}) {
  const descriptionId = useId();
  return (
    <EditSurface.Root
      open
      disablePointerDismissal={pending}
      onOpenChange={(open, event) => {
        if (open) return;
        if (pending) event.cancel();
        else onDismiss();
      }}
    >
      <EditSurface.Portal>
        <EditSurface.Backdrop className="dialog-backdrop" />
        <EditSurface.Popup
          initialFocus={initialFocus}
          finalFocus={finalFocus}
          aria-describedby={description ? descriptionId : undefined}
        >
          <div className="dialog-header">
            <EditSurface.Title>{title}</EditSurface.Title>
          </div>
          {description && (
            <p id={descriptionId} className={styles.editorDescription}>
              {description}
            </p>
          )}
          {children}
        </EditSurface.Popup>
      </EditSurface.Portal>
    </EditSurface.Root>
  );
}
