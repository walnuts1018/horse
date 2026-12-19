import type { Meta, StoryObj } from "@storybook/react-vite";

import { useState } from "react";

import { PurchaseMergeAction } from "../../src/pages/ledger/ui/purchase-merge-action";
import { storyHousehold, StorySurface } from "./fixtures";

const selected = [
  {
    id: "one",
    merchant: "駅前スーパー",
    occurredAt: "2026-12-01T10:00:00+09:00",
    revision: 1,
    totalYen: 100,
    reviewStatus: "CONFIRMED",
    status: "POSTED",
  },
  {
    id: "two",
    merchant: "駅前スーパー",
    occurredAt: "2026-12-01T10:00:00+09:00",
    revision: 2,
    totalYen: 200,
    reviewStatus: "CONFIRMED",
    status: "POSTED",
  },
] as const;

function PurchaseMergeStory() {
  const [merged, setMerged] = useState(false);
  return (
    <StorySurface>
      {merged ? (
        <output>会計を1件に統合しました。</output>
      ) : (
        <PurchaseMergeAction
          household={storyHousehold}
          selected={[...selected]}
          onApplied={() => setMerged(true)}
        />
      )}
    </StorySurface>
  );
}

const meta = {
  title: "確認操作/会計の統合",
  component: PurchaseMergeStory,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof PurchaseMergeStory>;

export default meta;
type Story = StoryObj<typeof meta>;
export const Confirmed: Story = {};
