import type { Meta, StoryObj } from "@storybook/react-vite";

import { Suspense } from "react";

import type { PurchaseDraft } from "../../src/shared/lib";

import { encodeSharedPurchaseDraft } from "../../src/pages/purchase-create/model/shared-purchase-draft";
import { writeSharedPurchaseDraftRecovery } from "../../src/pages/purchase-create/model/shared-purchase-draft-recovery";
import { SharedPurchaseDraftPage } from "../../src/pages/purchase-create/ui/shared-purchase-draft-page";
import {
  mockStoryApi,
  storyBankId,
  storyFoodCategoryId,
  storyHousehold,
  storySharedPoolId,
  storyViewerId,
  StorySurface,
} from "./fixtures";

type State = "populated" | "empty" | "notFound" | "conflict" | "saveFailure" | "notification";
const draftIdFor = (state: State) => `settings-story-draft-${state}`;

const emptyDraft: PurchaseDraft = {
  merchant: "",
  occurredAt: "2026-12-18T18:30",
  paymentAutoTotal: true,
  itemName: "",
  itemAmount: "",
  categoryId: "",
  items: [],
};
const sampleDraft: PurchaseDraft = {
  ...emptyDraft,
  merchant: "青果店",
  paymentAllocations: [{ paymentAccountId: storyBankId, amountYen: "760" }],
  items: [
    {
      key: "story-draft-apples",
      name: "りんご",
      amount: "480",
      categoryId: storyFoodCategoryId,
      allocations: [{ poolId: storySharedPoolId, weight: 1 }],
    },
    {
      key: "story-draft-bananas",
      name: "バナナ",
      amount: "280",
      categoryId: storyFoodCategoryId,
      allocations: [{ poolId: storySharedPoolId, weight: 1 }],
    },
  ],
};

function setupDraft(state: State) {
  const id = draftIdFor(state);
  const storageKey = `horse:shared-purchase-draft-recovery:v1:${encodeURIComponent(id)}`;
  const previousRecovery = window.localStorage.getItem(storageKey);
  window.localStorage.removeItem(storageKey);

  let record = {
    id,
    householdId: storyHousehold.id,
    revision: state === "conflict" ? 3 : 1,
    payload: encodeSharedPurchaseDraft(state === "empty" ? emptyDraft : sampleDraft),
    createdAt: "2026-12-18T09:30:00Z",
    updatedAt: "2026-12-18T09:35:00Z",
  };
  if (state === "saveFailure" || state === "conflict" || state === "notification") {
    writeSharedPurchaseDraftRecovery({
      draftId: id,
      householdId: storyHousehold.id,
      baseRevision: 1,
      payload: encodeSharedPurchaseDraft({ ...sampleDraft, merchant: "青果店 西口" }),
    });
  }
  let failNextSave = state === "saveFailure";
  let notify: ((revision: number) => void) | undefined;
  let finishFirstSave: (() => void) | undefined;
  let notificationRequested = false;
  const deliverNotification = () => {
    if (!notificationRequested || !notify || !finishFirstSave) return;
    notificationRequested = false;
    notify(2);
  };
  const requestNotification = () => {
    notificationRequested = true;
    deliverNotification();
  };
  if (state === "notification") {
    window.addEventListener("story:draft-notification", requestNotification, { once: true });
  }
  const resetApi = mockStoryApi({
    graphqlEvents:
      state === "notification"
        ? () =>
            new ReadableStream({
              start(controller) {
                notify = (revision) => {
                  const payload = JSON.stringify({
                    data: { sharedPurchaseDraftChanges: { cursor: String(revision) } },
                  });
                  controller.enqueue(new TextEncoder().encode(`event: next\ndata: ${payload}\n\n`));
                };
                deliverNotification();
              },
            })
        : undefined,
    graphql: {
      SharedPurchaseDraftQuery: () => {
        if (finishFirstSave) {
          // 再取得結果を処理するマイクロタスクを、最初の保存応答より先に実行する。
          const finish = finishFirstSave;
          finishFirstSave = undefined;
          window.setTimeout(finish, 0);
        }
        return { sharedPurchaseDraft: state === "notFound" ? null : record };
      },
      PurchaseHistoryQuery: () => ({ purchases: { edges: [] } }),
      PurchaseDefaultsQuery: () => ({ purchaseDefaults: [] }),
      ProductSuggestionsQuery: () => ({ productSuggestions: [] }),
      UpdateSharedPurchaseDraftMutation: async (variables) => {
        if (failNextSave) {
          failNextSave = false;
          return {
            updateSharedPurchaseDraft: {
              __typename: "SharedPurchaseDraftUserError",
              code: "CONFLICT",
              message: "共有下書きを保存できませんでした。",
            },
          };
        }
        if (typeof variables.payload === "string") {
          record = { ...record, revision: record.revision + 1, payload: variables.payload };
        }
        if (state === "notification" && record.revision === 2) {
          await new Promise<void>((resolve) => {
            finishFirstSave = resolve;
            deliverNotification();
          });
        }
        return {
          updateSharedPurchaseDraft: {
            __typename: "UpdateSharedPurchaseDraftSuccess",
            result: record,
          },
        };
      },
    },
  });
  return () => {
    window.removeEventListener("story:draft-notification", requestNotification);
    resetApi();
    if (previousRecovery === null) window.localStorage.removeItem(storageKey);
    else window.localStorage.setItem(storageKey, previousRecovery);
  };
}

function DraftStory({ state = "populated" }: { state?: State }) {
  return (
    <StorySurface>
      <Suspense fallback={<p>読み込み中…</p>}>
        <SharedPurchaseDraftPage
          household={storyHousehold}
          memberId={storyViewerId}
          draftId={draftIdFor(state)}
          onBack={() => {}}
          onQueued={() => {}}
          onUnsavedChanges={() => {}}
        />
      </Suspense>
    </StorySurface>
  );
}

const meta = {
  title: "画面/共有下書き",
  component: DraftStory,
  parameters: { layout: "fullscreen" },
  beforeEach: ({ args }) => setupDraft(args.state ?? "populated"),
} satisfies Meta<typeof DraftStory>;

export default meta;
type Story = StoryObj<typeof meta>;

export const PurchaseDraftExample: Story = { name: "明細あり" };
export const EmptyDraft: Story = { name: "新しい下書き", args: { state: "empty" } };
export const MissingDraft: Story = { name: "下書きを開けない", args: { state: "notFound" } };
export const ConflictingDraft: Story = {
  name: "別の端末と競合",
  args: { state: "conflict" },
  globals: { viewport: { value: "mobile", isRotated: false } },
};
export const SaveFailure: Story = {
  name: "保存エラーと再試行",
  args: { state: "saveFailure" },
  globals: { viewport: { value: "narrow", isRotated: false } },
};
export const OwnSaveNotification: Story = { args: { state: "notification" } };
