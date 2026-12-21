import { X } from "lucide-react";
import { useRef, type ReactNode } from "react";

import { EditSurface } from "../../../shared/ui";

import "./ledger-edit-surface.css";

export function LedgerEditSurface({
  title,
  open,
  busy = false,
  dirty = false,
  finalFocus,
  requestClose,
  onClosed,
  children,
}: {
  title: string;
  open: boolean;
  busy?: boolean;
  dirty?: boolean;
  finalFocus: () => HTMLElement | null;
  requestClose: () => unknown;
  onClosed?: () => void;
  children: ReactNode;
}) {
  const heading = useRef<HTMLHeadingElement>(null);
  return (
    <EditSurface.Root
      open={open}
      disablePointerDismissal={busy || dirty}
      onOpenChangeComplete={(open) => {
        if (!open) onClosed?.();
      }}
      onOpenChange={(next, event) => {
        if (next) return;
        if (busy || dirty) event.cancel();
        if (!busy) void requestClose();
      }}
    >
      <EditSurface.Portal>
        <EditSurface.Backdrop className="dialog-backdrop" />
        <EditSurface.Popup
          className="ledger-edit-surface"
          initialFocus={heading}
          finalFocus={finalFocus}
        >
          <header className="dialog-header">
            <EditSurface.Title ref={heading} tabIndex={-1}>
              {title}
            </EditSurface.Title>
            <EditSurface.Close
              type="button"
              className="button icon-button"
              aria-label="閉じる"
              disabled={busy}
            >
              <X size={18} aria-hidden />
            </EditSurface.Close>
          </header>
          {children}
        </EditSurface.Popup>
      </EditSurface.Portal>
    </EditSurface.Root>
  );
}
