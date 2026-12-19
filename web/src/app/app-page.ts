export const householdPagePaths = {
  home: "/households/$householdId",
  ledger: "/households/$householdId/ledger",
  new: "/households/$householdId/new",
  draft: "/households/$householdId/new",
  settlement: "/households/$householdId/settlement",
  review: "/households/$householdId/review",
  analysis: "/households/$householdId/analysis",
  settings: "/households/$householdId/settings",
} as const;

export type AppPage = keyof typeof householdPagePaths;

export const isAppPage = (value: unknown): value is AppPage =>
  typeof value === "string" && Object.hasOwn(householdPagePaths, value);
