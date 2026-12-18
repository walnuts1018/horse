import type { ReactNode } from "react";

import { ChevronRight } from "lucide-react";

function InlineError({ message }: { message: string }) {
  return (
    <div className="inline-error" role="alert">
      <span>!</span>
      {message}
    </div>
  );
}
function EmptyState({
  icon,
  title,
  action,
  onClick,
  actionLink,
  compact = false,
}: {
  icon: ReactNode;
  title: string;
  action?: string;
  onClick?: () => void;
  actionLink?: ReactNode;
  compact?: boolean;
}) {
  return (
    <div className={compact ? "empty-state compact" : "empty-state"}>
      {icon}
      <span>{title}</span>
      {actionLink ??
        (action ? (
          <button className="text-button" type="button" onClick={onClick}>
            {action} <ChevronRight size={15} />
          </button>
        ) : null)}
    </div>
  );
}

export { InlineError, EmptyState };
