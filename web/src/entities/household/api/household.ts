import { commitMutation, fetchQuery } from "react-relay";

import {
  ApiError,
  getRelayEnvironment,
  MutationUserError,
  type Household,
  type HouseholdQuery,
  type HouseholdsQuery,
  type CreateHouseholdMutation,
  type CreateHouseholdMutation$variables,
  type AcceptHouseholdInvitationMutation,
  type AcceptHouseholdInvitationMutation$variables,
} from "../../../shared/api";
import { mapHousehold } from "./map-household";
import {
  acceptHouseholdInvitationMutation,
  createHouseholdMutation,
  householdQuery,
  householdsQuery,
} from "./operations";

export async function readHouseholds(): Promise<Array<{ id: string; name: string }>> {
  const data = await fetchQuery<HouseholdsQuery>(
    getRelayEnvironment(),
    householdsQuery,
    {},
    { fetchPolicy: "network-only" },
  ).toPromise();
  if (!data) throw new Error("家計簿一覧を取得できませんでした");
  return data.households.map(({ id, name }) => ({ id, name }));
}

export async function readHousehold(id: string): Promise<Household> {
  const data = await fetchQuery<HouseholdQuery>(
    getRelayEnvironment(),
    householdQuery,
    { id },
    { fetchPolicy: "network-only" },
  ).toPromise();
  if (!data?.household) throw new Error("家計簿を取得できませんでした");
  return mapHousehold(data.household);
}

export function createHousehold(
  input: CreateHouseholdMutation$variables["input"],
): Promise<{ id: string; name: string }> {
  return new Promise((resolve, reject) =>
    commitMutation<CreateHouseholdMutation>(getRelayEnvironment(), {
      mutation: createHouseholdMutation,
      variables: { input },
      onCompleted: (response, errors) => {
        if (errors?.length) {
          reject(new ApiError(errors[0]?.message ?? "GraphQLエラーが発生しました"));
          return;
        }
        const result = response.createHousehold;
        switch (result.__typename) {
          case "CreateHouseholdSuccess":
            if (!result.result) {
              reject(new Error("家計簿を作成できませんでした"));
              return;
            }
            resolve(result.result);
            return;
          case "MutationError":
            reject(
              new MutationUserError(result.message ?? "家計簿を作成できませんでした", result.code),
            );
            return;
          default:
            reject(new Error(`未対応の家計簿作成結果です: ${result.__typename}`));
        }
      },
      onError: reject,
    }),
  );
}

export function acceptHouseholdInvitation(
  input: AcceptHouseholdInvitationMutation$variables["input"],
): Promise<{ id: string; name: string }> {
  return new Promise((resolve, reject) =>
    commitMutation<AcceptHouseholdInvitationMutation>(getRelayEnvironment(), {
      mutation: acceptHouseholdInvitationMutation,
      variables: { input },
      onCompleted: (response, errors) => {
        if (errors?.length) {
          reject(new ApiError(errors[0]?.message ?? "GraphQLエラーが発生しました"));
          return;
        }
        const result = response.acceptHouseholdInvitation;
        switch (result.__typename) {
          case "AcceptHouseholdInvitationSuccess":
            if (!result.result) {
              reject(new Error("家計簿への参加を完了できませんでした"));
              return;
            }
            resolve({ id: result.result.id, name: result.result.name });
            return;
          case "AcceptHouseholdInvitationUserError":
          case "MutationError":
            reject(
              new MutationUserError(
                result.message ?? "家計簿への参加を完了できませんでした",
                result.code,
              ),
            );
            return;
          default:
            reject(new Error(`未対応の招待受け入れ結果です: ${result.__typename}`));
        }
      },
      onError: reject,
    }),
  );
}
