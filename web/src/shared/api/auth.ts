import { isRecord } from "../lib/guard";
import { ApiError } from "./errors";

export async function getViewer(): Promise<{ id: string; displayName: string; email?: string }> {
  const response = await fetch("/auth/me", { credentials: "include" });
  if (!response.ok)
    throw new ApiError(`Session API returned ${response.status}`, undefined, response.status);
  const data: unknown = await response.json();
  if (isRecord(data) && data.authenticated === false)
    throw new ApiError("ログインが必要です", "UNAUTHENTICATED", 401);
  const viewer = isRecord(data) ? data.viewer : undefined;
  if (!isRecord(viewer) || typeof viewer.id !== "string")
    throw new ApiError("ログイン情報を取得できませんでした");
  return {
    id: viewer.id,
    displayName: typeof viewer.displayName === "string" ? viewer.displayName : "メンバー",
    email: typeof viewer.email === "string" ? viewer.email : undefined,
  };
}
