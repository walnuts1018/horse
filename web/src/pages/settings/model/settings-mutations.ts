import type { Household } from "../../../shared/api";

import { errorMessage } from "../../../shared/lib";
import {
  createCategory as createCategoryMutation,
  deleteCategory as deleteCategoryMutation,
  setCategoryArchived as setCategoryArchivedMutation,
  updateCategoryName as updateCategoryNameMutation,
} from "../api/category-management";

export function useSettingsMutations({
  household,
  onRefresh,
  onNotice,
  markFormClean,
  setPending,
}: {
  household: Household;
  onRefresh: () => Promise<void>;
  onNotice: (message: string, kind?: "success" | "error" | "warning" | "info") => void;
  markFormClean: (formID: string) => void;
  setPending: (operation: string, pending: boolean) => void;
}) {
  const addCategory = async (name: string) => {
    setPending("settings", true);
    try {
      await createCategoryMutation({ householdId: household.id, name });
      markFormClean("create-category");
      onNotice("カテゴリを追加しました", "success");
      try {
        await onRefresh();
      } catch {
        onNotice("カテゴリは追加されました。画面を再読み込みしてください。", "warning");
      }
    } finally {
      setPending("settings", false);
    }
  };

  const archiveCategory = async (categoryId: string, archived: boolean) => {
    setPending("settings", true);
    try {
      await setCategoryArchivedMutation({ categoryId, archived });
      await onRefresh();
      onNotice(archived ? "カテゴリを非表示にしました" : "カテゴリを再表示しました", "success");
    } catch (reason) {
      onNotice(errorMessage(reason), "error");
    } finally {
      setPending("settings", false);
    }
  };

  const renameCategory = async (categoryId: string, name: string): Promise<boolean> => {
    setPending("settings", true);
    try {
      await updateCategoryNameMutation({ categoryId, name });
      await onRefresh();
      onNotice("カテゴリ名を保存しました", "success");
      return true;
    } catch (reason) {
      onNotice(errorMessage(reason), "error");
      return false;
    } finally {
      setPending("settings", false);
    }
  };

  const deleteCategory = async (categoryId: string) => {
    setPending("settings", true);
    try {
      await deleteCategoryMutation({ categoryId });
      onNotice("カテゴリを削除しました", "success");
      try {
        await onRefresh();
      } catch {
        onNotice("カテゴリは削除されました。画面を再読み込みしてください。", "warning");
      }
    } finally {
      setPending("settings", false);
    }
  };

  return {
    addCategory,
    archiveCategory,
    renameCategory,
    deleteCategory,
  };
}
