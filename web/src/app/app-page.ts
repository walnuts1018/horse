export type AppPage =
  | "home"
  | "ledger"
  | "new"
  | "draft"
  | "settlement"
  | "analysis"
  | "imports"
  | "settings";

const appPages = new Set<string>([
  "home",
  "ledger",
  "new",
  "draft",
  "settlement",
  "analysis",
  "imports",
  "settings",
]);

export const isAppPage = (value: unknown): value is AppPage =>
  typeof value === "string" && appPages.has(value);
