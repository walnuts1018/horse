import { describe, expect, it } from "vitest";

import { assertGraphQLMutationSuccess } from "./commit-mutation";
import { MutationUserError } from "./household";

describe("assertGraphQLMutationSuccess", () => {
  it("業務エラーはサーバーの文言とコードを保ったMutationUserErrorとして投げる", () => {
    expect(() =>
      assertGraphQLMutationSuccess(
        {
          __typename: "SettlementUserError",
          message: "精算済みのため変更できません",
          code: "BAD_USER_INPUT",
        },
        "RecordSettlementSuccess",
        "記録できませんでした",
      ),
    ).toThrow(MutationUserError);

    const error = new MutationUserError("精算済みのため変更できません", "BAD_USER_INPUT");
    expect(error.message).toBe("精算済みのため変更できません");
    expect(error.code).toBe("BAD_USER_INPUT");
  });

  it("メッセージのない業務エラーは呼び出し側の文言を使う", () => {
    expect(() =>
      assertGraphQLMutationSuccess(
        { __typename: "MutationError", message: null },
        "RecordSettlementSuccess",
        "記録できませんでした",
      ),
    ).toThrow("記録できませんでした");
  });
});
