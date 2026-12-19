import type { Meta, StoryObj } from "@storybook/react-vite";

import { useCallback, useState } from "react";
import { expect, userEvent, within } from "storybook/test";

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

function setupSettings() {
  let scheduled = true;
  return mockStoryApi({
    graphql: graphQL,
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
    await expect(canvas.getByRole("button", { name: /^脱退$/ })).toBeVisible();
    await expect(canvas.getByRole("button", { name: "オーナーを移譲" })).toBeVisible();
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
