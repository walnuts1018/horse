import { z } from "zod";

const alias = z.object({ alias_name: z.string(), display_name: z.string() });
const payload = z.object({ aliases: z.array(alias) });
export type MerchantAlias = z.infer<typeof alias>;

type Change =
  | ({ action: "save"; expected_display_name?: string } & MerchantAlias)
  | { action: "remove"; alias_name: string; expected_display_name: string };

export const merchantAliasQueryKey = (householdId: string) => ["merchant-aliases", householdId];

async function aliases(householdId: string, signal?: AbortSignal, change?: Change) {
  const response = await fetch("/purchases/merchant-aliases/" + encodeURIComponent(householdId), {
    signal,
    ...(change && {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(change),
    }),
  });
  const result: unknown = await response.json().catch(() => null);
  if (!response.ok) {
    const error = z.object({ message: z.string() }).safeParse(result);
    throw new Error(error.success ? error.data.message : "店舗の設定を読み込めませんでした。");
  }
  return payload.parse(result).aliases;
}

export const readMerchantAliases = (householdId: string, signal: AbortSignal) =>
  aliases(householdId, signal);

export const changeMerchantAliases = (householdId: string, change: Change) =>
  aliases(householdId, undefined, change);
