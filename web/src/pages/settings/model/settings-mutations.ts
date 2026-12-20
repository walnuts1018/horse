import { useState, type SubmitEvent } from "react";

import type { Household } from "../../../shared/api";

import { errorMessage } from "../../../shared/lib";
import {
  createCategory as createCategoryMutation,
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
  const [categoryName, setCategoryName] = useState("");

  const saveMutation = async (mutation: () => Promise<void>, formID: string): Promise<boolean> => {
    setPending("settings", true);
    try {
      await mutation();
      await onRefresh();
      markFormClean(formID);
      onNotice("設定を保存しました", "success");
      return true;
    } catch (reason) {
      onNotice(errorMessage(reason), "error");
      return false;
    } finally {
      setPending("settings", false);
    }
  };

  const addCategory = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    const form = event.currentTarget;
    const parent = new FormData(form).get("parentId");
    const parentId = typeof parent === "string" && parent !== "" ? parent : null;
    void saveMutation(
      () =>
        createCategoryMutation({ householdId: household.id, name: categoryName.trim(), parentId }),
      "create-category",
    ).then((saved) => {
      if (saved) {
        form.reset();
        setCategoryName("");
      }
    });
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

  return {
    addCategory,
    archiveCategory,
    categoryName,
    renameCategory,
    setCategoryName,
  };
}
