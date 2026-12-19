export type AppPage = "home" | "ledger" | "new" | "draft" | "settlement" | "review" | "settings";

const appPages = new Set<string>([
  "home",
  "ledger",
  "new",
  "draft",
  "settlement",
  "review",
  "settings",
]);

export const isAppPage = (value: unknown): value is AppPage =>
  typeof value === "string" && appPages.has(value);
