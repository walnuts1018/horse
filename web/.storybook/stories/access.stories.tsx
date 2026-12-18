import type { Meta, StoryObj } from "@storybook/react-vite";

import { fn } from "storybook/test";

import { HorseSignIn, HouseholdSelection } from "../../src/pages/access";
import { storyHousehold, StorySurface } from "./fixtures";

const meta = {
  title: "画面/ログインと家計簿",
  parameters: { layout: "fullscreen" },
} satisfies Meta;

export default meta;

type Story = StoryObj<typeof meta>;

const loginHref = "#login";
const householdActions = {
  onSelect: fn(),
  onCreated: fn(),
  onCreate: fn(async (name: string) => ({ id: "story-new-household", name })),
};

export const SignIn: Story = {
  render: () => <HorseSignIn loginHref={loginHref} />,
};

export const SignInWithInvitation: Story = {
  render: () => <HorseSignIn loginHref={loginHref} pendingInvitation="story-invitation" />,
};

export const SignInError: Story = {
  render: () => <HorseSignIn loginHref={loginHref} error="ログイン情報を取得できませんでした" />,
};

export const FirstHousehold: Story = {
  render: () => (
    <StorySurface>
      <HouseholdSelection households={[]} {...householdActions} />
    </StorySurface>
  ),
};

export const ChooseHousehold: Story = {
  render: () => (
    <StorySurface>
      <HouseholdSelection
        households={[storyHousehold, { id: "story-second-household", name: "実家の家計簿" }]}
        {...householdActions}
      />
    </StorySurface>
  ),
};

export const CreateHouseholdError: Story = {
  render: () => (
    <StorySurface>
      <HouseholdSelection
        households={[]}
        {...householdActions}
        onCreate={async () => {
          throw new Error("家計簿を作成できませんでした");
        }}
      />
    </StorySurface>
  ),
};
