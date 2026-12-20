import { fetchQuery } from "react-relay";

import {
  commitGraphQLMutation,
  getRelayEnvironment,
  type CategoryParentEditQuery,
  type UpdateCategoryParentMutation,
  type UpdateCategoryParentMutation$variables,
  readGraphQLMutationResult,
  type CreateCategoryMutation,
  type CreateCategoryMutation$variables,
  type SetCategoryArchivedMutation,
  type SetCategoryArchivedMutation$variables,
  type UpdateCategoryNameMutation,
  type UpdateCategoryNameMutation$variables,
  type SetDefaultAllocationMutation,
  type SetDefaultAllocationMutation$variables,
} from "../../../shared/api";
import {
  categoryParentEditQuery,
  createCategoryMutation,
  updateCategoryParentMutation,
  setCategoryArchivedMutation,
  updateCategoryNameMutation,
  setDefaultAllocationMutation,
} from "./operations";

export function createCategory(input: CreateCategoryMutation$variables["input"]): Promise<void> {
  return commitGraphQLMutation<CreateCategoryMutation, void>(
    createCategoryMutation,
    { input },
    (response) => {
      readGraphQLMutationResult(
        response.createCategory,
        "CreateCategorySuccess",
        "カテゴリを作成できませんでした",
        "未対応のカテゴリ作成結果です",
      );
    },
  );
}

export function setCategoryArchived(
  input: SetCategoryArchivedMutation$variables["input"],
): Promise<void> {
  return commitGraphQLMutation<SetCategoryArchivedMutation, void>(
    setCategoryArchivedMutation,
    { input },
    (response) => {
      readGraphQLMutationResult(
        response.setCategoryArchived,
        "SetCategoryArchivedSuccess",
        "カテゴリを更新できませんでした",
        "未対応のカテゴリ更新結果です",
      );
    },
  );
}

export function updateCategoryName(
  input: UpdateCategoryNameMutation$variables["input"],
): Promise<void> {
  return commitGraphQLMutation<UpdateCategoryNameMutation, void>(
    updateCategoryNameMutation,
    { input },
    (response) => {
      readGraphQLMutationResult(
        response.updateCategoryName,
        "UpdateCategoryNameSuccess",
        "カテゴリ名を更新できませんでした",
        "未対応のカテゴリ名更新結果です",
      );
    },
  );
}

export function setDefaultAllocation(
  input: SetDefaultAllocationMutation$variables["input"],
): Promise<void> {
  return commitGraphQLMutation<SetDefaultAllocationMutation, void>(
    setDefaultAllocationMutation,
    { input },
    (response) => {
      readGraphQLMutationResult(
        response.setDefaultAllocation,
        "SetDefaultAllocationSuccess",
        "標準の負担割合を保存できませんでした",
        "未対応の標準負担割合の保存結果です",
      );
    },
  );
}

export async function readCategoryParent(householdId: string, categoryId: string) {
  const result = await fetchQuery<CategoryParentEditQuery>(
    getRelayEnvironment(),
    categoryParentEditQuery,
    { householdId, categoryId },
    { fetchPolicy: "network-only" },
  ).toPromise();
  if (!result?.categoryParentEdit) throw new Error("カテゴリが見つかりませんでした");
  return result.categoryParentEdit;
}

export function updateCategoryParent(
  input: UpdateCategoryParentMutation$variables["input"],
): Promise<void> {
  return commitGraphQLMutation<UpdateCategoryParentMutation, void>(
    updateCategoryParentMutation,
    { input },
    (response) => {
      readGraphQLMutationResult(
        response.updateCategoryParent,
        "UpdateCategoryParentSuccess",
        "上位カテゴリを保存できませんでした",
        "未対応のカテゴリ更新結果です",
      );
    },
  );
}
