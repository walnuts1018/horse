import { z } from "zod";

const endpoint = "/auth/mcp-link";
const linkStatus = z.object({ linked: z.boolean() });
const linkStart = z.object({ authorizationUrl: z.string().url() });

export async function readMcpAccountLink(signal: AbortSignal) {
  const response = await fetch(endpoint, { signal, cache: "no-store" });
  if (response.status === 404) return null;
  if (!response.ok) throw new Error("アカウントの連携状況を確認できませんでした。");
  return linkStatus.parse(await response.json()).linked;
}

export async function startMcpAccountLink(householdId: string) {
  const response = await fetch(endpoint, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ householdId }),
  });
  if (!response.ok) throw new Error("アカウントの連携を開始できませんでした。");
  const result = linkStart.parse(await response.json());
  const destination = new URL(result.authorizationUrl);
  const localDevelopment =
    import.meta.env.DEV && ["localhost", "127.0.0.1", "[::1]"].includes(destination.hostname);
  if (
    (destination.protocol !== "https:" &&
      !(localDevelopment && destination.protocol === "http:")) ||
    destination.username ||
    destination.password
  ) {
    throw new Error("アカウントの連携先を確認できませんでした。");
  }
  return destination.href;
}

export async function removeMcpAccountLink() {
  const response = await fetch(endpoint, { method: "DELETE" });
  if (!response.ok) throw new Error("アカウントの連携を解除できませんでした。");
}
