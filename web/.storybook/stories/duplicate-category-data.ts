import type { Household } from "../../src/shared/api";

import { storyDailyCategoryId, storyFoodCategoryId } from "./fixtures";

export const differentlyParentedCategories = [
  { id: "story-food-parent", name: "食費", archived: false },
  { id: "story-daily-parent", name: "日用品", archived: false },
  { id: storyFoodCategoryId, name: "買い物", parentId: "story-food-parent", archived: false },
  { id: storyDailyCategoryId, name: "買い物", parentId: "story-daily-parent", archived: false },
] satisfies Household["categories"];
