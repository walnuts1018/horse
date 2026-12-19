import { z } from "zod";

import { ApiError } from "../../../shared/api";

const memo = z.object({
  text: z.string(),
  revision: z.number().int().nonnegative(),
  editable: z.boolean(),
  maxLength: z.number().int().positive(),
});

function url(purchaseId: string) {
  return `/purchases/${encodeURIComponent(purchaseId)}/memo`;
}

async function parseResponse(response: Response) {
  if (!response.ok) {
    throw new ApiError(
      response.status === 400
        ? "会計メモの入力内容を確認してください。"
        : "会計メモを取得・保存できませんでした。",
      undefined,
      response.status,
    );
  }
  return memo.parse(await response.json());
}

export async function readPurchaseMemo(purchaseId: string, signal?: AbortSignal) {
  return parseResponse(
    await fetch(url(purchaseId), {
      signal,
      credentials: "include",
      cache: "no-store",
    }),
  );
}

export async function updatePurchaseMemo(
  purchaseId: string,
  input: { text: string; expectedRevision: number },
) {
  return parseResponse(
    await fetch(url(purchaseId), {
      method: "PUT",
      credentials: "include",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(input),
    }),
  );
}
