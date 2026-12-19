import { afterEach, expect, it, vi } from "vitest";

import {
  clearTransferIntent,
  getFundingIntent,
  getTransferIntent,
  saveFundingIntent,
  saveTransferIntent,
  type TransferIntent,
} from "./pending-ledger-mutations";

afterEach(() => {
  vi.unstubAllGlobals();
});

it("only restores the signed-in user's intents for the current household", () => {
  const values = new Map<string, string>();
  vi.stubGlobal("window", {
    localStorage: {
      getItem: (key: string) => values.get(key) ?? null,
      setItem: (key: string, value: string) => values.set(key, value),
      removeItem: (key: string) => values.delete(key),
    },
  });
  const owner = { householdId: "shared-household", viewerId: "owner" };
  const member = { ...owner, viewerId: "member" };
  const transfer: TransferIntent = {
    idempotencyKey: "retry-key",
    input: {
      householdId: owner.householdId,
      idempotencyKey: "retry-key",
      fromMemberId: "payer",
      toMemberId: "recipient",
      paymentAccountId: null,
      destinationAccountId: null,
      amountYen: 1200,
      occurredAt: "2026-12-20T00:00:00Z",
      description: "pending repayment",
      kind: "REPAYMENT",
      loanId: "loan",
    },
  };
  const deposit = {
    idempotencyKey: "deposit-key",
    input: {
      householdId: owner.householdId,
      memberId: "payer",
      amountYen: 1300,
      occurredAt: transfer.input.occurredAt,
      idempotencyKey: "deposit-key",
    },
  };

  const legacy = "horse:settlement:transfer:shared-household:";
  const legacyFunding = "horse:settlement:funding:shared-household:payer";
  values.set(legacy, JSON.stringify(transfer));
  values.set(legacyFunding, JSON.stringify(deposit));
  expect(getTransferIntent(owner)).toBeNull();
  expect(getFundingIntent(owner, "payer")).toBeNull();

  saveTransferIntent(owner, transfer);
  saveFundingIntent(owner, "payer", deposit);
  expect(getTransferIntent({ ...owner, householdId: "other" })).toBeNull();
  expect(getTransferIntent(member)).toBeNull();
  expect(getFundingIntent(member, "payer")).toBeNull();
  expect(getTransferIntent(owner)).toEqual(transfer);
  expect(getFundingIntent(owner, "payer")).toEqual(deposit);
  expect(() => getTransferIntent({ ...owner, viewerId: "" })).toThrow();

  clearTransferIntent(member);
  expect(getTransferIntent(owner)).toEqual(transfer);
  clearTransferIntent(owner, "old-key");
  expect(getTransferIntent(owner)).toEqual(transfer);
  clearTransferIntent(owner, transfer.idempotencyKey);
  expect(getTransferIntent(owner)).toBeNull();
  expect(values.has(legacy)).toBe(true);
  expect(values.has(legacyFunding)).toBe(true);
});
