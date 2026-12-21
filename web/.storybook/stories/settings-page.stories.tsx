import type { Meta, StoryObj } from "@storybook/react-vite";

import { useCallback, useState } from "react";
import { expect, userEvent, waitFor, within } from "storybook/test";

import type { SettingsTab } from "../../src/pages/settings/model/settings-navigation";

import { SettingsHouseholdSwitcher, SettingsPage } from "../../src/pages/settings";
import { householdMemberId, type Household } from "../../src/shared/api";
import { isRecord } from "../../src/shared/lib";
import { Notice, type NoticeKind } from "../../src/shared/ui";
import { mockStoryApi, storyHousehold, storyViewerId, StorySurface } from "./fixtures";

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

const parentStoryHousehold = {
  ...storyHousehold,
  categories: [
    { id: "parent-story-food", name: "食費", archived: false },
    { id: "parent-story-snacks", name: "おやつ", archived: false },
    { id: "parent-story-sundries", name: "日用品", archived: false },
    {
      id: "parent-story-other-snacks",
      name: "おやつ",
      parentId: "parent-story-sundries",
      archived: false,
    },
    {
      id: "parent-story-chocolate",
      name: "チョコレート",
      parentId: "parent-story-snacks",
      archived: false,
    },
  ],
} satisfies Household;

function setupSettings() {
  let scheduled = true;
  let parent: string | null = null;
  let revision = 1;
  const categoryId = "parent-story-snacks";
  return mockStoryApi({
    graphql: {
      ...graphQL,
      CategoryParentEditQuery: () => ({
        categoryParentEdit: { categoryId, parentId: parent, revision },
      }),
      UpdateCategoryParentMutation: ({ input }: Record<string, unknown>) => {
        if (
          !isRecord(input) ||
          input.categoryId !== categoryId ||
          input.expectedRevision !== revision ||
          input.parentId !== "parent-story-food"
        ) {
          return {
            updateCategoryParent: {
              __typename: "UpdateCategoryParentUserError",
              code: "CONFLICT",
              message: "カテゴリが更新されました",
            },
          };
        }
        parent = input.parentId;
        revision += 1;
        return {
          updateCategoryParent: {
            __typename: "UpdateCategoryParentSuccess",
            result: { categoryId, parentId: parent, revision },
          },
        };
      },
    },
    http: (request) => {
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
  const households = [
    household,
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

export const Allocation: Story = { name: "負担", args: { initialTab: "allocation" } };
export const Catalog: Story = { name: "分類", args: { initialTab: "catalog" } };
export const Data: Story = { name: "データ", args: { initialTab: "data" }, globals: narrow };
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
    await expect(await canvas.findByText("2026-11-20")).toBeVisible();
    await expect(canvas.getByText("2026-12-15")).toBeVisible();
  },
};

export const DeleteConfirmation: Story = {
  name: "削除前の書き出し",
  args: { initialTab: "data" },
  globals: narrow,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(canvas.getByRole("button", { name: /^家計簿を削除$/ }));
    const dialog = await within(canvasElement.ownerDocument.body).findByRole("dialog");
    await expect(within(dialog).getByRole("link", { name: "JSONを書き出す" })).toHaveAttribute(
      "download",
    );
    await expect(within(dialog).getByRole("link", { name: "添付ファイルを開く" })).toBeVisible();
  },
};

export const CatalogParent: Story = {
  name: "上位カテゴリの変更",
  args: { initialTab: "catalog", household: parentStoryHousehold },
  globals: narrow,
  play: async ({ canvasElement }) => {
    const dialogSurface = within(canvasElement.ownerDocument.body);
    const canvas = within(canvasElement);
    const trigger = await canvas.findByRole("button", {
      name: "最上位のおやつの操作",
    });
    await expect(canvas.getByRole("button", { name: "日用品のおやつの操作" })).toBeVisible();
    const open = async () => {
      await userEvent.click(trigger);
      await userEvent.click(dialogSurface.getByRole("menuitem", { name: /^上位カテゴリを変更$/ }));
    };
    await open();
    const dialog = within(await dialogSurface.findByRole("alertdialog"));
    const parent = await dialog.findByRole("combobox", { name: "上位カテゴリ" });
    await waitFor(() => expect(parent).toBeEnabled());
    const save = dialog.getByRole("button", { name: "保存" });
    await expect(save).toBeDisabled();
    await expect(dialog.queryByRole("option", { name: /チョコレート/ })).not.toBeInTheDocument();
    await userEvent.selectOptions(parent, dialog.getByRole("option", { name: "食費" }));
    await expect(save).toBeEnabled();
    await userEvent.click(save);
    await expect(await canvas.findByText("上位カテゴリを保存しました")).toBeVisible();
    await open();
    const reopened = within(await dialogSurface.findByRole("alertdialog"));
    await waitFor(() =>
      expect(reopened.getByRole("combobox", { name: "上位カテゴリ" })).toHaveValue(
        "parent-story-food",
      ),
    );
  },
};
