import { AlertDialog } from "@base-ui/react/alert-dialog";
import { useRef, type ReactNode } from "react";

type ConfirmDialogProps = {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  title: string;
  description: ReactNode;
  confirmLabel: string;
  cancelLabel?: string;
  tone?: "primary" | "danger";
  confirmDisabled?: boolean;
  cancelDisabled?: boolean;
  finalFocus?: () => HTMLElement | null;
  onConfirm: () => void;
  children?: ReactNode;
};

export function ConfirmDialog({
  open,
  onOpenChange,
  title,
  description,
  confirmLabel,
  cancelLabel = "キャンセル",
  tone = "primary",
  confirmDisabled = false,
  cancelDisabled = false,
  finalFocus,
  onConfirm,
  children,
}: ConfirmDialogProps) {
  const cancelRef = useRef<HTMLButtonElement>(null);

  return (
    <AlertDialog.Root open={open} onOpenChange={onOpenChange}>
      <AlertDialog.Portal>
        <AlertDialog.Backdrop className="dialog-backdrop" />
        <AlertDialog.Popup
          className="panel dialog-popup"
          initialFocus={cancelRef}
          finalFocus={finalFocus}
        >
          <div className="dialog-header">
            <AlertDialog.Title>{title}</AlertDialog.Title>
          </div>
          <AlertDialog.Description className="confirm-dialog-description">
            {description}
          </AlertDialog.Description>
          {children}
          <div className="confirm-dialog-actions">
            <AlertDialog.Close
              ref={cancelRef}
              type="button"
              className="button button-soft"
              disabled={cancelDisabled}
            >
              {cancelLabel}
            </AlertDialog.Close>
            <button
              type="button"
              className={tone === "danger" ? "button button-danger" : "button button-primary"}
              disabled={confirmDisabled}
              onClick={onConfirm}
            >
              {confirmLabel}
            </button>
          </div>
        </AlertDialog.Popup>
      </AlertDialog.Portal>
    </AlertDialog.Root>
  );
}
