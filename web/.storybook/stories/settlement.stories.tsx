import type { Meta, StoryObj } from "@storybook/react-vite";

import { expect, fn, userEvent, within } from "storybook/test";

import { SettlementPage } from "../../src/pages/settlement";
import {
  clearFundingIntent,
  getFundingIntent,
  saveFundingIntent,
} from "../../src/pages/settlement/model/pending-ledger-mutations";
import { isRecord } from "../../src/shared/lib";
import { mockStoryApi, storyHousehold, storyViewerId, StorySurface } from "./fixtures";
import { householdGraphql, pageConnection } from "./household-data";

const rejectedRepaymentAmount = 1200;
const correctedRepaymentAmount = 600;

const meta = {
  title: "画面/精算",
  component: SettlementPage,
  args: { household: storyHousehold, viewerId: storyViewerId, onUnsavedChanges: fn() },
  parameters: { layout: "fullscreen" },
  decorators: [
    (Story) => (
      <StorySurface>
        <Story />
      </StorySurface>
    ),
  ],
  beforeEach: ({ parameters }) => {
    const graphql = Array.isArray(parameters.settlementBalances)
      ? withBalances(parameters.settlementBalances, parameters.pendingComparison === true)
      : householdGraphql;
    let rejectedRepaymentKey: string | undefined;
    const savedEventSource = globalThis.EventSource;
    class FixtureEventSource extends EventTarget {
      onopen: (() => void) | null = null;
      onmessage: ((event: MessageEvent<string>) => void) | null = null;
      constructor(url: string) {
        super();
        const params = new URL(url, location.href).searchParams;
        window.addEventListener("horse:settlement-event", this.emit);
        window.addEventListener("horse:settlement-connect", this.connect);
        queueMicrotask(this.connect);
        if (parameters.live && params.get("after") !== "latest") {
          throw new Error("Settlement must resume from the latest household event");
        }
      }
      private connect = () => this.onopen?.();
      private emit = (event: Event) => {
        if (!(event instanceof MessageEvent) || typeof event.data !== "string") return;
        this.onmessage?.(event);
      };
      close() {
        window.removeEventListener("horse:settlement-event", this.emit);
        window.removeEventListener("horse:settlement-connect", this.connect);
        this.onopen = null;
      }
    }
    Object.defineProperty(globalThis, "EventSource", { value: FixtureEventSource, writable: true });
    let activityHeadReads = 0;
    let releaseActivityRefresh: (() => void) | undefined;
    const releaseRefresh = () => releaseActivityRefresh?.();
    if (parameters.pauseActivityRefresh) {
      window.addEventListener("horse:resume-activity-refresh", releaseRefresh);
    }
    const paginatedActivity = async (variables: Record<string, unknown>) => {
      if (variables.after) {
        window.dispatchEvent(new Event("horse:read-activity-page"));
      } else if (++activityHeadReads === 2) {
        await new Promise<void>((resolve) => {
          releaseActivityRefresh = resolve;
          window.dispatchEvent(new Event("horse:activity-refresh-paused"));
        });
      }
      return householdGraphql.SettlementActivityQuery(variables);
    };
    let netYen = 600;
    let depositYen = 0;
    let pendingDeposit: string | undefined;
    let rejectedDeposit = false;
    let holdReply: Promise<void> | undefined;
    let resumeReply: (() => void) | undefined;
    const receiveBalance = (event: Event) => {
      if (!(event instanceof MessageEvent) || typeof event.data !== "number") return;
      netYen = event.data;
    };
    const pause = () => {
      holdReply = new Promise((resolve) => {
        resumeReply = resolve;
      });
    };
    const resume = () => {
      resumeReply?.();
      holdReply = undefined;
    };
    const liveSettlement = async (variables: Record<string, unknown>) => {
      const balance = netYen;
      const settlement = householdGraphql.SettlementQuery(variables).settlement;
      window.dispatchEvent(new Event("horse:read-settlement"));
      await holdReply;
      return {
        settlement: {
          ...settlement,
          pendingPreview: { ...settlement.pendingPreview, differences: [] },
          actuals: {
            ...settlement.actuals,
            members: settlement.actuals.members.map((member, index) =>
              Object.assign(member, { netYen: index === 0 ? balance : -balance }),
            ),
          },
        },
      };
    };
    if (parameters.live) {
      window.addEventListener("horse:settlement-balance", receiveBalance);
      window.addEventListener("horse:pause-settlement", pause);
      window.addEventListener("horse:resume-settlement", resume);
    }
    if (parameters.legacyFunding) {
      saveFundingIntent(legacyFundingScope, storyViewerId, legacyFundingIntent);
    }
    const restore = mockStoryApi({
      graphql: {
        ...graphql,
        ...(parameters.live && { SettlementQuery: liveSettlement }),
        ...(parameters.pauseActivityRefresh && { SettlementActivityQuery: paginatedActivity }),
        ...(parameters.recordTransfer && { SettlementRecordTransferMutation: recordTransfer }),
        ...(parameters.noLoans && {
          LoanBalancesQuery: () => ({ loanBalances: pageConnection([]) }),
        }),
        ...(parameters.recordDeposit && { SettlementRecordSharedDepositMutation: recordDeposit }),
        ...(parameters.suggestedDeposit && {
          SettlementQuery: (variables: Record<string, unknown>) => {
            const { settlement } = householdGraphql.SettlementQuery(variables);
            return {
              settlement: {
                ...settlement,
                actuals: {
                  ...settlement.actuals,
                  sharedCarryYen: depositYen,
                  members: settlement.actuals.members.map((member, index) => ({
                    ...member,
                    netYen: index === 1 ? member.netYen + depositYen : member.netYen,
                  })),
                },
              },
            };
          },
          SettlementRecordSharedDepositMutation: (variables: Record<string, unknown>) => {
            const { input } = variables;
            if (
              typeof input !== "object" ||
              input === null ||
              !("amountYen" in input) ||
              typeof input.amountYen !== "number"
            ) {
              throw new Error("Expected a numeric shared deposit amount");
            }
            if (parameters.retryDepositMemo) {
              if (!("description" in input) || input.description !== "12月分を入金") {
                throw new Error("Expected the shared deposit memo");
              }
              if (!rejectedDeposit) {
                rejectedDeposit = true;
                return {
                  recordSharedDeposit: {
                    __typename: "RecordFundingUserError",
                    code: "BAD_INPUT",
                    message: "入金を記録できませんでした。",
                  },
                };
              }
              const payload = JSON.stringify(input);
              if (pendingDeposit === undefined) {
                pendingDeposit = payload;
                throw new Error("入金の結果を取得できませんでした。");
              }
              if (pendingDeposit !== payload) {
                throw new Error("Expected the same input and idempotency key when retrying");
              }
            }
            depositYen += input.amountYen;
            return recordDeposit(variables);
          },
        }),
        ...(parameters.legacyFunding && { SettlementRecordFundingMutation: recordLegacyFunding }),
        ...(parameters.rejectRepaymentOnce && {
          SettlementRecordRepaymentMutation: ({ input }: Record<string, unknown>) => {
            if (!isRecord(input) || typeof input.idempotencyKey !== "string") {
              throw new Error("Expected a repayment with an idempotency key");
            }
            if (rejectedRepaymentKey === undefined) {
              if (input.amountYen !== rejectedRepaymentAmount) {
                throw new Error("Expected the original repayment amount");
              }
              rejectedRepaymentKey = input.idempotencyKey;
              return {
                recordRepayment: {
                  __typename: "RecordRepaymentUserError",
                  __isMutationError: "RecordRepaymentUserError",
                  code: "CONFLICT",
                  message: "貸付残高が更新されました。",
                },
              };
            }
            if (
              input.amountYen !== correctedRepaymentAmount ||
              input.idempotencyKey === rejectedRepaymentKey
            ) {
              throw new Error("Expected a corrected repayment with a new idempotency key");
            }
            return {
              recordRepayment: {
                __typename: "RecordRepaymentSuccess",
                result: { __typename: "RepaymentTransferLedgerEntry", id: "story-repayment" },
              },
            };
          },
        }),
      },
    });
    return () => {
      restore();
      globalThis.EventSource = savedEventSource;
      window.removeEventListener("horse:settlement-balance", receiveBalance);
      window.removeEventListener("horse:pause-settlement", pause);
      window.removeEventListener("horse:resume-settlement", resume);
      resume();
      window.removeEventListener("horse:resume-activity-refresh", releaseRefresh);
      releaseRefresh();
      if (parameters.legacyFunding) clearFundingIntent(legacyFundingScope, storyViewerId);
    };
  },
} satisfies Meta<typeof SettlementPage>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Balances: Story = {};
export const ActivityRefresh: Story = { parameters: { pauseActivityRefresh: true } };

const recordTransfer = fn(() => ({
  recordTransfer: {
    __typename: "RecordTransferSuccess",
    result: { __typename: "AdvanceTransferLedgerEntry", id: "story-transfer" },
  },
}));

export const MemberTransfer: Story = {
  args: { household: { ...storyHousehold, id: "story-member-transfer", accounts: [] } },
  parameters: { recordTransfer: true, noLoans: true },
};

export const LiveBalances: Story = { parameters: { live: true } };

const recordDeposit = fn((_variables: Record<string, unknown>) => ({
  recordSharedDeposit: { __typename: "RecordSharedDepositSuccess", depositId: "story-funding" },
}));

export const Deposit: Story = {
  globals: { viewport: { value: "mobile", isRotated: false } },
  args: { household: { ...storyHousehold, id: "story-settlement-deposit", pools: [] } },
  parameters: { settlementBalances: [0, 0], recordDeposit: true },
  play: async ({ canvas, canvasElement }) => {
    recordDeposit.mockClear();
    await userEvent.click(await canvas.findByRole("button", { name: "入金を記録" }));
    const dialog = await within(canvasElement.ownerDocument.body).findByRole("dialog", {
      name: "共用への入金",
    });
    const form = within(dialog);
    const amount = form.getByRole("textbox", { name: "入金額" });
    await expect(amount).toHaveValue("");
    await expect(form.queryByLabelText("入金先")).not.toBeInTheDocument();
    await userEvent.selectOptions(form.getByLabelText("入金した人"), storyViewerId);
    await userEvent.type(amount, "2500");
    await userEvent.click(form.getByRole("button", { name: "入金を記録" }));
    await expect(await canvas.findByText("入金を記録しました")).toBeVisible();
    await expect(recordDeposit).toHaveBeenCalledTimes(1);
    await expect(recordDeposit.mock.calls[0]?.[0].input).toEqual({
      householdId: "story-settlement-deposit",
      memberId: storyViewerId,
      amountYen: 2500,
      occurredAt: expect.any(String),
      idempotencyKey: expect.any(String),
    });
  },
};

const legacyHousehold = { ...storyHousehold, id: "story-settlement-legacy" };
const legacyFundingScope = { viewerId: storyViewerId, householdId: legacyHousehold.id };
const legacyFundingIntent = {
  idempotencyKey: "story-legacy-in-flight",
  input: {
    householdId: legacyHousehold.id,
    memberId: storyViewerId,
    poolId: "story-legacy-pool",
    amountYen: 2500,
    occurredAt: "2026-12-19T00:00:00Z",
    idempotencyKey: "story-legacy-in-flight",
  },
};
const recordLegacyFunding = fn((_variables: Record<string, unknown>) => ({
  recordFunding: {
    __typename: "RecordFundingSuccess",
    result: { __typename: "FundingLedgerEntry", id: "story-old-funding" },
  },
}));

export const LegacyPendingDeposit: Story = {
  args: { household: legacyHousehold },
  parameters: { legacyFunding: true, recordDeposit: true, settlementBalances: [0, 0] },
  play: async ({ canvas }) => {
    recordDeposit.mockClear();
    recordLegacyFunding.mockClear();
    await userEvent.click(await canvas.findByRole("button", { name: "入金を再試行" }));
    await expect(await canvas.findByText("入金を記録しました")).toBeVisible();
    await expect(recordLegacyFunding).toHaveBeenCalledTimes(1);
    await expect(recordLegacyFunding).toHaveBeenCalledWith({
      input: legacyFundingIntent.input,
    });
    await expect(recordDeposit).not.toHaveBeenCalled();
    await expect(getFundingIntent(legacyFundingScope, storyViewerId)).toBeNull();
  },
};

export const PastMonth: Story = {
  globals: { viewport: { value: "narrow", isRotated: false } },
  play: async ({ canvas }) => {
    await userEvent.click(await canvas.findByRole("button", { name: "前の月" }));
    await expect(await canvas.findByRole("heading", { name: "現在の未精算額" })).toBeVisible();
    await expect(await canvas.findByRole("heading", { name: "月別の内訳" })).toBeVisible();
    await expect(canvas.queryByRole("button", { name: "月を締める" })).not.toBeInTheDocument();
  },
};

const withBalances = (amounts: readonly number[], pendingComparison: boolean) => ({
  ...householdGraphql,
  SettlementQuery: (variables: Record<string, unknown>) => {
    const { settlement } = householdGraphql.SettlementQuery(variables);
    const lines = settlement.lines.map((line, index) => ({
      ...line,
      amountDueYen: amounts[index] ?? line.amountDueYen,
    }));
    const members = settlement.actuals.members.map((member, index) => ({
      ...member,
      netYen: -(amounts[index] ?? -member.netYen),
    }));
    return {
      settlement: {
        ...settlement,
        actuals: {
          ...settlement.actuals,
          members,
          sharedCarryYen: members.reduce((sum, { netYen }) => sum + netYen, 0),
          unknownPayerYen: pendingComparison ? 1_200 : 0,
        },
        lines,
        ...("pendingPreview" in settlement && {
          pendingPreview: {
            lines,
            differences:
              pendingComparison && members[1]
                ? [{ memberId: members[1].memberId, amountDueDifferenceYen: 400 }]
                : [],
          },
        }),
      },
    };
  },
});

export const Paid: Story = {
  name: "支払いなし",
  globals: { viewport: { value: "narrow", isRotated: false } },
  args: { household: { ...storyHousehold, id: "story-settlement-paid" } },
  parameters: { settlementBalances: [0, 0] },
  play: async ({ canvas }) => {
    await expect(await canvas.findByText("未精算なし", { exact: true })).toBeVisible();
    await expect(canvas.queryByText("未確認を含む")).not.toBeInTheDocument();
    await expect(canvas.queryByLabelText("入金先")).not.toBeInTheDocument();
  },
};

export const Mixed: Story = {
  name: "支払いと繰越",
  globals: { viewport: { value: "narrow", isRotated: false } },
  args: { household: { ...storyHousehold, id: "story-settlement-mixed" } },
  parameters: { settlementBalances: [2750, -4200] },
  play: async ({ canvas }) => {
    await expect(
      await canvas.findByText("共用口座の残り（記録上）", { exact: true }),
    ).toBeVisible();
    await expect(canvas.queryByText("未確認を含む")).not.toBeInTheDocument();
  },
};

export const PendingPurchases: Story = {
  name: "未確認の差額",
  parameters: { settlementBalances: [-200, 500], pendingComparison: true },
  globals: { viewport: { value: "mobile", isRotated: false } },
  play: async ({ canvas }) => {
    const link = await canvas.findByRole("link", { name: "確認待ちの会計を見る" });
    await expect(link).toHaveAttribute(
      "href",
      expect.stringContaining("reviewStatusFilter=PENDING"),
    );
  },
};

export const SuggestedDeposit: Story = {
  parameters: { suggestedDeposit: true },
};

export const DepositMemoRetry: Story = {
  parameters: { suggestedDeposit: true, retryDepositMemo: true },
  args: { household: { ...storyHousehold, id: "story-deposit-memo-retry" } },
};

export const RepaymentRejected: Story = {
  parameters: { rejectRepaymentOnce: true },
  args: { household: { ...storyHousehold, id: "story-repayment-rejected" } },
  play: async ({ canvas, canvasElement }) => {
    await userEvent.click(await canvas.findByRole("button", { name: /^返済を記録$/ }));
    const form = within(
      await within(canvasElement.ownerDocument.body).findByRole("form", { name: "返済の記録" }),
    );
    const amount = form.getByRole("textbox", { name: /^金額/ });
    await userEvent.type(amount, String(rejectedRepaymentAmount));
    await userEvent.click(form.getByRole("button", { name: /^返済を記録$/ }));
    await expect(await form.findByText("貸付残高が更新されました。")).toBeVisible();
    await expect(amount).toBeEnabled();
    await expect(amount).toHaveValue(String(rejectedRepaymentAmount));
    await userEvent.clear(amount);
    await userEvent.type(amount, String(correctedRepaymentAmount));
    await userEvent.click(form.getByRole("button", { name: /^返済を記録$/ }));
    await expect(await canvas.findByText("返済を記録しました")).toBeVisible();
  },
};

export const SearchActivity: Story = {
  name: "日付と金額で入出金を探す",
  globals: { viewport: { value: "narrow", isRotated: false } },
  play: async ({ canvas, canvasElement }) => {
    const page = within(canvasElement.ownerDocument.body);
    const history = within(await canvas.findByRole("region", { name: "入出金履歴" }));
    await expect(await history.findByText("精算送金", { selector: "b" })).toBeVisible();
    await userEvent.click(history.getByRole("button", { name: "絞り込み" }));
    const filters = within(await page.findByRole("dialog", { name: "入出金の絞り込み" }));
    await userEvent.type(filters.getByLabelText("開始日"), "2026-12-01");
    await userEvent.type(filters.getByLabelText("終了日"), "2026-12-01");
    await userEvent.type(filters.getByLabelText("金額(円)"), "2100");
    await userEvent.click(filters.getByRole("button", { name: "適用" }));
    await expect(await history.findByText("共用口座", { exact: true })).toBeVisible();
    await expect(history.queryByText("精算送金", { selector: "b" })).not.toBeInTheDocument();
  },
};

export const SingleMemberDeposit: Story = {
  parameters: { suggestedDeposit: true },
  args: {
    household: {
      ...storyHousehold,
      id: "story-single-member-deposit",
      members: storyHousehold.members.filter(({ id }) => id === "story-taro"),
    },
  },
};
