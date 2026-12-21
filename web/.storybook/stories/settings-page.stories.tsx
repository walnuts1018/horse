import type { Meta, StoryObj } from "@storybook/react-vite";

import { useCallback, useState } from "react";
import { expect, userEvent, within } from "storybook/test";

import type { SettingsTab } from "../../src/pages/settings/model/settings-navigation";

import { SettingsHouseholdSwitcher, SettingsPage } from "../../src/pages/settings";
import { householdMemberId, type Household } from "../../src/shared/api";
import { isRecord } from "../../src/shared/lib";
import { Notice, type NoticeKind } from "../../src/shared/ui";
import {
  mockStoryApi,
  storyFoodCategoryId,
  storyHousehold,
  storyViewerId,
  StorySurface,
} from "./fixtures";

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
  MemberAllocationHistoryQuery: () => ({
    memberAllocationHistory: [
      {
        version: 3,
        effectiveFrom: "2090-01-01",
        allocations: storyHousehold.members.map((member, index) => ({
          memberId: member.id,
          memberName: member.displayName,
          weight: index + 2,
        })),
      },
      {
        version: 2,
        effectiveFrom: "2026-12-15",
        allocations: storyHousehold.members.map((member, index) => ({
          memberId: member.id,
          memberName: member.displayName,
          weight: index + 2,
        })),
      },
      {
        version: 1,
        effectiveFrom: "2026-11-20",
        allocations: storyHousehold.members.map((member, index) => ({
          memberId: member.id,
          memberName: member.displayName,
          weight: index + 1,
        })),
      },
    ],
  }),
  HouseholdInvitationsQuery: () => ({
    householdInvitations: {
      edges: [],
      pageInfo: { endCursor: null, hasNextPage: false },
      totalCount: 0,
    },
  }),
};

let fixtureCategories = storyHousehold.categories;

function setupSettings() {
  let scheduled = true;
  let color: number | null = 0;
  fixtureCategories = storyHousehold.categories;
  return mockStoryApi({
    graphql: {
      ...graphQL,
      CreateCategoryMutation: ({ input }) => {
        if (!isRecord(input) || typeof input.name !== "string" || "parentId" in input) {
          return {
            createCategory: {
              __typename: "CreateCategoryUserError",
              code: "BAD_INPUT",
              message: "カテゴリ名を確認してください。",
            },
          };
        }
        const id = "new-category";
        fixtureCategories = [...fixtureCategories, { id, name: input.name, archived: false }];
        return { createCategory: { __typename: "CreateCategorySuccess", result: { id } } };
      },
      DeleteCategoryMutation: ({ input }) => {
        if (!isRecord(input) || input.categoryId !== "new-category") {
          return {
            deleteCategory: {
              __typename: "DeleteCategoryUserError",
              code: "CONFLICT",
              message: "会計で使用中です。削除する代わりに非表示にできます。",
            },
          };
        }
        fixtureCategories = fixtureCategories.filter(({ id }) => id !== input.categoryId);
        return { deleteCategory: { __typename: "DeleteCategorySuccess" } };
      },
    },
    http: (request) => {
      if (new URL(request.url).pathname.startsWith("/purchases/category-colors/")) {
        const row = () => ({
          category_id: storyFoodCategoryId,
          chart_color: color !== null && color <= 5 ? color : null,
          chart_color_index: color,
        });
        if (request.method === "GET") return Response.json({ colors: [row()] });
        return request.json().then((input: unknown) => {
          if (
            !isRecord(input) ||
            input.category_id !== storyFoodCategoryId ||
            !(typeof input.chart_color === "number" || input.chart_color === null)
          ) {
            return new Response(null, { status: 400 });
          }
          color = input.chart_color;
          return Response.json(row());
        });
      }

      if (!new URL(request.url).pathname.startsWith("/purchases/member-allocation-schedule/")) {
        return undefined;
      }
      if (request.method === "GET") {
        return Response.json(scheduled ? [{ effective_from: "2090-01-01", version: "3" }] : []);
      }
      if (request.method !== "POST") return new Response(null, { status: 400 });
      return request.json().then((input: unknown) => {
        if (
          isRecord(input) &&
          input.action === "cancel" &&
          input.original_date === "2090-01-01" &&
          input.expected_version === "3"
        ) {
          scheduled = false;
          return new Response(null, { status: 204 });
        }
        return new Response(null, { status: 400 });
      });
    },
  });
}

function SettingsStory({
  initialTab = "members",
  household = storyHousehold,
  viewerId = storyViewerId,
}: {
  initialTab?: SettingsTab;
  household?: Household;
  viewerId?: string;
}) {
  const [tab, setTab] = useState(initialTab);
  const [categories, setCategories] = useState(household.categories);
  const households = [
    { ...household, categories },
    { ...household, id: "story-other-household", name: "もう一冊の家計簿" },
  ];
  const [activeHouseholdId, setActiveHouseholdId] = useState(household.id);
  const active = households.find(({ id }) => id === activeHouseholdId) ?? household;
  const [notice, setNotice] = useState<{ message: string; kind: NoticeKind } | null>(null);
  const onNotice = useCallback((message: string, kind: NoticeKind = "info") => {
    setNotice({ message, kind });
  }, []);
  return (
    <StorySurface>
      {notice && <Notice message={notice.message} kind={notice.kind} />}
      <SettingsPage
        key={active.id}
        household={active}
        householdSwitcher={
          <SettingsHouseholdSwitcher
            household={active}
            households={households}
            onSelect={setActiveHouseholdId}
            onCreate={() => {}}
          />
        }
        viewerId={viewerId}
        onLeave={() => {}}
        onRefresh={async () => setCategories(fixtureCategories)}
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

export const Allocation: Story = { name: "負担", args: { initialTab: "allocation" } };
export const Catalog: Story = { name: "分類", args: { initialTab: "catalog" } };
export const Data: Story = { name: "書き出し", args: { initialTab: "export" }, globals: narrow };
export const Payment: Story = {
  name: "決済手段",
  args: { initialTab: "accounts" },
  globals: narrow,
};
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
    const body = within(canvasElement.ownerDocument.body);
    await userEvent.click(canvas.getByRole("button", { name: "花子のその他の操作" }));
    await expect(body.getByRole("menuitem", { name: "家計簿から脱退" })).toBeVisible();
    await userEvent.keyboard("{Escape}");
    await userEvent.click(canvas.getByRole("button", { name: "太郎のその他の操作" }));
    await expect(body.getByRole("menuitem", { name: "オーナーを移譲" })).toBeVisible();
    await userEvent.keyboard("{Escape}");
  },
};

export const AllocationHistory: Story = {
  name: "負担割合の履歴",
  args: { initialTab: "allocation" },
  globals: mobile,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(canvas.getByText("負担割合の履歴", { exact: true }));
    await expect(canvasElement.querySelector(`time[datetime="2026-11-20"]`)).toBeVisible();
    await expect(canvasElement.querySelector(`time[datetime="2026-12-15"]`)).toBeVisible();
  },
};

export const DeleteConfirmation: Story = {
  name: "削除前の書き出し",
  args: { initialTab: "delete" },
  globals: narrow,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(canvas.getByRole("button", { name: /^家計簿を削除$/ }));
    const dialog = await within(canvasElement.ownerDocument.body).findByRole("dialog");
    await expect(within(dialog).getByRole("link", { name: "JSONを書き出す" })).toHaveAttribute(
      "download",
    );
    await expect(within(dialog).getByRole("link", { name: "添付ファイルを確認" })).toBeVisible();
  },
};
