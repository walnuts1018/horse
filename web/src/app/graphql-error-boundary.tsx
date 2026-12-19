import type { ReactNode } from "react";

import { RetryBoundary } from "../shared/ui";

export function GraphQLErrorBoundary({ children }: { children: ReactNode }) {
  return (
    <RetryBoundary className="panel route-error" message="画面を開けませんでした">
      {children}
    </RetryBoundary>
  );
}
