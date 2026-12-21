import type { Household } from "../../src/shared/api";

import { storyDailyCategoryId, storyFoodCategoryId } from "./fixtures";

export const similarNamedCategories = [
  { id: "story-food-parent", name: "食費", archived: false },
  { id: "story-daily-parent", name: "日用品", archived: false },
  { id: storyFoodCategoryId, name: "食費の買い物", archived: false },
  { id: storyDailyCategoryId, name: "日用品の買い物", archived: false },
] satisfies Household["categories"];
