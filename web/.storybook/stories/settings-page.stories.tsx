import type { Meta, StoryObj } from "@storybook/react-vite";

import { useCallback, useState } from "react";
import { expect, userEvent, within } from "storybook/test";

import type { SettingsTab } from "../../src/pages/settings/model/settings-navigation";

import { SettingsPage } from "../../src/pages/settings/ui/settings-page";
import { householdMemberId, type Household } from "../../src/shared/api";
import { isRecord } from "../../src/shared/lib";
import { Notice, type NoticeKind } from "../../src/shared/ui";
import {
  mockStoryApi,
  storyBankId,
  storyCardId,
  storyFoodCategoryId,
  storyHousehold,
  storySharedPoolId,
  storyViewerId,
  StorySurface,
} from "./fixtures";

const recordedAt = "2026-12-15T03:00:00Z";
const connection = <T extends { id: string }>(...nodes: T[]) => ({
  edges: nodes.map((node) => ({ cursor: node.id, node })),
  pageInfo: { endCursor: nodes.at(-1)?.id ?? null, hasNextPage: false },
  totalCount: nodes.length,
});

const graphQL = {
  MemberAllocationDefaultsQuery: () => ({
    memberAllocationDefaults: storyHousehold.members.map((member, index) => ({
      memberId: member.id,
      weight: index + 2,
    })),
  }),
  SetMemberAllocationDefaultsMutation: ({ input }: Record<string, unknown>) => ({
    setMemberAllocationDefaults: {
      __typename: "SetMemberAllocationDefaultsSuccess",
      effectiveFrom:
        isRecord(input) && typeof input.effectiveFrom === "string" ? input.effectiveFrom : null,
    },
  }),
  PaymentIdentifiersQuery: () => ({
    paymentIdentifiers: [
      {
        id: "settings-story-payment-label",
        label: "VISA •1234",
        payer: "SHARED",
        memberId: null,
        usedByMemberId: storyViewerId,
      },
    ],
  }),
  AccountBalancesQuery: () => ({
    accountBalances: storyHousehold.accounts.map((account, index) => ({
      accountId: account.id,
      balanceYen: 174_000 - index * 20_000,
      currency: "JPY",
    })),
  }),
  AccountBalanceAnalysisQuery: ({ accountId, from, to }: Record<string, unknown>) => ({
    accountBalanceAnalysis: {
      accountId,
      from,
      to,
      currency: "JPY",
      openingBalanceYen: 126_000,
      closingBalanceYen: 174_000,
      changes: {
        edges: [
          {
            cursor: "settings-story-balance",
            node: {
              occurredAt: recordedAt,
              source: { __typename: "AccountIncome", id: "settings-story-income" },
              description: "共同口座への入金",
              changeYen: 48_000,
              balanceYen: 174_000,
            },
          },
        ],
        pageInfo: { endCursor: "settings-story-balance", hasNextPage: false },
        totalCount: 1,
      },
    },
  }),
  AccountIncomesQuery: () => ({
    accountIncomes: connection({
      id: "settings-story-income",
      householdId: storyHousehold.id,
      accountId: storyBankId,
      occurredAt: recordedAt,
      amountYen: 48_000,
      currency: "JPY",
      description: "共同口座への入金",
      createdAt: recordedAt,
    }),
  }),
  AccountMovementsQuery: () => ({
    accountMovements: connection({
      id: "settings-story-movement",
      householdId: storyHousehold.id,
      kind: "CARD_BILL_PAYMENT",
      occurredAt: recordedAt,
      fromAccountId: storyBankId,
      fromAccount: { id: storyBankId, name: "生活費口座" },
      toAccountId: storyCardId,
      toAccount: { id: storyCardId, name: "家計カード" },
      amountYen: 12_800,
      currency: "JPY",
      description: "12月分",
      createdAt: recordedAt,
    }),
  }),
  AllocationRulesQuery: () => ({
    allocationRules: connection({
      id: "settings-story-food-rule",
      householdId: storyHousehold.id,
      target: { __typename: "Category", id: storyFoodCategoryId, name: "食費" },
      revision: 1,
      allocations: [{ poolId: storySharedPoolId, poolName: "生活費", weight: 1 }],
    }),
  }),
  ProductCatalogQuery: () => ({
    productCatalog: connection({
      id: "settings-story-product",
      householdId: storyHousehold.id,
      name: "玄米",
      normalizedName: "玄米",
      categoryId: storyFoodCategoryId,
      archived: false,
      revision: 1,
      variants: [],
    }),
  }),
  TagsQuery: () => ({
    tags: connection({
      id: "settings-story-tag",
      householdId: storyHousehold.id,
      name: "まとめ買い",
      archived: false,
      revision: 1,
    }),
  }),
  BudgetsQuery: () => ({
    budgets: connection({
      id: "settings-story-budget",
      householdId: storyHousehold.id,
      categoryId: storyFoodCategoryId,
      name: "月の食費",
      amountYen: 45_000,
      actualYen: 26_700,
      remainingYen: 18_300,
      startsOn: "2026-01-01",
      endsOn: null,
      archived: false,
      revision: 1,
    }),
  }),
  RecurringExpensesQuery: () => ({
    recurringExpenses: connection({
      id: "settings-story-recurring",
      householdId: storyHousehold.id,
      name: "通信費",
      merchant: "架空光回線",
      amountYen: 4_800,
      currency: "JPY",
      categoryId: null,
      paymentAccountId: storyBankId,
      cadence: "MONTHLY",
      startsOn: "2026-01-01",
      nextDueOn: "2027-01-10",
      endsOn: null,
      archived: false,
      revision: 1,
    }),
  }),
  RecurringExpenseMatchCandidatesQuery: () => ({ purchases: connection() }),
  FundingSchedulesQuery: () => ({
    fundingSchedules: connection({
      id: "settings-story-funding",
      householdId: storyHousehold.id,
      memberId: storyViewerId,
      poolId: storySharedPoolId,
      amountYen: 45_000,
      cadence: "MONTHLY",
      startsOn: "2026-01-01",
      endsOn: null,
      active: true,
      createdAt: recordedAt,
    }),
  }),
  HouseholdInvitationsQuery: () => ({
    householdInvitations: connection({
      __typename: "PendingHouseholdInvitation",
      id: "settings-story-invitation",
      householdId: storyHousehold.id,
      expiresAt: "2027-01-18T00:00:00Z",
      createdAt: recordedAt,
    }),
  }),
};

function setupSettings({ accountLoadError = false } = {}) {
  return mockStoryApi({
    graphql: {
      ...graphQL,
      AccountBalanceAnalysisQuery: (variables) => {
        if (accountLoadError) throw new Error("残高履歴を取得できませんでした。");
        return graphQL.AccountBalanceAnalysisQuery(variables);
      },
    },
  });
}

function SettingsStory({
  initialTab = "accounts",
  household = storyHousehold,
  viewerId = storyViewerId,
}: {
  initialTab?: SettingsTab;
  household?: Household;
  viewerId?: string;
}) {
  const [tab, setTab] = useState(initialTab);
  const [notice, setNotice] = useState<{ message: string; kind: NoticeKind } | null>(null);
  const onNotice = useCallback((message: string, kind: NoticeKind = "info") => {
    setNotice({ message, kind });
  }, []);
  return (
    <StorySurface>
      {notice && <Notice message={notice.message} kind={notice.kind} />}
      <SettingsPage
        household={household}
        viewerId={viewerId}
        onLeave={() => {}}
        onRefresh={async () => {}}
        onNotice={onNotice}
        onUnsavedChanges={() => {}}
        activeTab={tab}
        onSelectTab={setTab}
      />
    </StorySurface>
  );
}

const meta = {
  title: "画面/設定",
  component: SettingsStory,
  parameters: { layout: "fullscreen" },
  beforeEach: () => setupSettings(),
} satisfies Meta<typeof SettingsStory>;

export default meta;
type Story = StoryObj<typeof meta>;

const mobile = { viewport: { value: "mobile", isRotated: false } };
const narrow = { viewport: { value: "narrow", isRotated: false } };

export const Accounts: Story = { name: "口座", globals: mobile };
export const Allocation: Story = { name: "負担", args: { initialTab: "allocation" } };
export const Catalog: Story = { name: "分類", args: { initialTab: "catalog" } };
export const Planning: Story = { name: "予算・予定", args: { initialTab: "planning" } };
export const Members: Story = { name: "メンバー", args: { initialTab: "members" } };

const rawViewerId = "00000000-0000-0000-0000-000000000e2e";
export const MembersWithAuthUuid: Story = {
  name: "ログイン中のオーナー",
  args: {
    initialTab: "members",
    viewerId: rawViewerId,
    household: {
      ...storyHousehold,
      id: "story-settings-auth-uuid",
      members: storyHousehold.members.map((member) =>
        member.id === storyViewerId ? { ...member, id: householdMemberId(rawViewerId) } : member,
      ),
    },
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(canvas.getByRole("button", { name: /^脱退$/ })).toBeVisible();
    await expect(canvas.getByRole("button", { name: "オーナーを移譲" })).toBeVisible();
  },
};
export const EmptyAccounts: Story = {
  name: "口座未登録",
  args: { household: { ...storyHousehold, id: "story-settings-no-accounts", accounts: [] } },
  globals: narrow,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(canvas.getByRole("button", { name: "決済元を追加" })).toBeVisible();
    await expect(canvas.queryByText("残高の増減")).not.toBeInTheDocument();
    await expect(canvas.queryByText("移動・カードの支払い")).not.toBeInTheDocument();
  },
};
export const BalanceHistory: Story = {
  name: "残高の増減",
  globals: mobile,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(canvas.getByText("残高の増減", { exact: true }));
    await expect(await canvas.findByText("期末残高")).toBeVisible();
  },
};
export const BalanceHistoryFailure: Story = {
  name: "残高の取得エラー",
  globals: mobile,
  beforeEach: () => setupSettings({ accountLoadError: true }),
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(canvas.getByText("残高の増減", { exact: true }));
    await expect(await canvas.findByRole("alert")).toHaveTextContent(
      "残高履歴を取得できませんでした",
    );
  },
};

export const RecordMovement: Story = {
  name: "口座間の移動",
  globals: mobile,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(canvas.getByLabelText("移動先", { exact: true })).not.toBeVisible();
    await userEvent.click(canvas.getByText("移動・カードの支払い", { exact: true }));
    await expect(canvas.getByLabelText("移動元", { exact: true })).toHaveValue(storyBankId);
    await expect(canvas.getByLabelText("移動先", { exact: true })).not.toHaveValue(storyBankId);
  },
};
export const CardPaymentOnly: Story = {
  name: "口座1つとカード",
  args: {
    household: {
      ...storyHousehold,
      id: "story-settings-card-payment",
      accounts: storyHousehold.accounts.filter(({ id }) => [storyBankId, storyCardId].includes(id)),
    },
  },
  globals: narrow,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(canvas.getByText("移動・カードの支払い", { exact: true }));
    const activity = within(canvas.getByRole("region", { name: "資金の記録" }));
    await expect(activity.getByLabelText("移動の種類", { exact: true })).toHaveValue(
      "CARD_BILL_PAYMENT",
    );
    await expect(canvas.getByLabelText("移動先", { exact: true })).toHaveValue(storyCardId);
  },
};

export const NoPaymentPools: Story = {
  name: "プール未設定",
  args: {
    household: {
      ...storyHousehold,
      id: "story-settings-no-payment-pools",
      accounts: [],
      pools: [],
      defaultAllocation: [],
    },
  },
  globals: narrow,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(canvas.getByRole("link", { name: "プールを追加" })).toHaveAttribute(
      "href",
      "#pool-settings",
    );
    await expect(canvas.getByRole("button", { name: "決済元を追加" })).toBeDisabled();
  },
};

export const SinglePaymentPool: Story = {
  name: "プール1件を自動選択",
  args: {
    household: {
      ...storyHousehold,
      id: "story-settings-one-payment-pool",
      accounts: [],
      pools: storyHousehold.pools.filter(({ id }) => id === storySharedPoolId),
    },
  },
  globals: narrow,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(canvas.getByLabelText("紐づくプール", { exact: true })).toHaveValue(
      storySharedPoolId,
    );
    await expect(canvas.getByRole("button", { name: "決済元を追加" })).toBeEnabled();
  },
};
