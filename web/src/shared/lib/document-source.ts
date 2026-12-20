const documentSourceLabels = new Map([
  ["receipt", "レシート"],
  ["order", "注文履歴"],
  ["email", "メール"],
  ["card", "カード明細"],
  ["bank", "銀行明細"],
]);

export const documentSourceKinds = [...documentSourceLabels.keys()];
export const sourceKindLabel = (kind: string) => documentSourceLabels.get(kind) ?? "証憑";
