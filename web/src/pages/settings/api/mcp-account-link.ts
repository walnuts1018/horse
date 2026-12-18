import { z } from "zod";

const endpoint = "/auth/mcp-link";
const pairingEndpoint = `${endpoint}/pairing`;
const linkStatus = z.object({ linked: z.boolean() });
const pairingTime = z.iso.datetime({ offset: true });
const pairingStatus = z.object({
  id: z.string().min(1),
  expiresAt: pairingTime,
  clientId: z.string().min(1).nullable(),
});
const pairingResponse = z.object({ pairing: pairingStatus.nullable() });
const pairingCode = pairingStatus.omit({ clientId: true }).extend({ code: z.string().min(1) });

export type McpPairing = z.infer<typeof pairingStatus>;
export type McpPairingCode = z.infer<typeof pairingCode>;

export async function readMcpAccountLink(signal: AbortSignal) {
  const response = await fetch(endpoint, { signal, cache: "no-store" });
  if (response.status === 404) return null;
  if (!response.ok) throw new Error("アカウントの連携状況を確認できませんでした。");
  return linkStatus.parse(await response.json()).linked;
}

export async function readMcpPairing(signal: AbortSignal) {
  const response = await fetch(pairingEndpoint, { signal, cache: "no-store" });
  if (!response.ok) throw new Error("連携状況を確認できませんでした。");
  const result = pairingResponse.safeParse(await response.json());
  if (!result.success) throw new Error("連携状況を確認できませんでした。");
  return result.data.pairing;
}

const postPairing = (url: string, body: { householdId: string } | { id: string }) =>
  fetch(url, {
    method: "POST",
    cache: "no-store",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });

export async function createMcpPairing(householdId: string) {
  const response = await postPairing(pairingEndpoint, { householdId });
  if (!response.ok) throw new Error("連携コードを発行できませんでした。");
  const result = pairingCode.safeParse(await response.json());
  if (!result.success) throw new Error("連携コードを確認できませんでした。");
  return result.data;
}

export async function approveMcpPairing(id: string) {
  const response = await postPairing(`${pairingEndpoint}/approve`, { id });
  if (response.status !== 204) throw new Error("アカウントを連携できませんでした。");
}

export async function cancelMcpPairing(id: string) {
  const response = await postPairing(`${pairingEndpoint}/cancel`, { id });
  if (response.status !== 204) throw new Error("連携コードを取り消せませんでした。");
}

export async function removeMcpAccountLink() {
  const response = await fetch(endpoint, { method: "DELETE" });
  if (!response.ok) throw new Error("アカウントの連携を解除できませんでした。");
}
