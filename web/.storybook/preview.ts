import type { Preview } from "@storybook/react-vite";

import { INITIAL_VIEWPORTS } from "storybook/viewport";

import "../src/app/styles/global.css";

const preview: Preview = {
  parameters: {
    viewport: {
      options: { narrow: INITIAL_VIEWPORTS.iphone5, mobile: INITIAL_VIEWPORTS.iphone12 },
    },
    controls: {
      matchers: {
        color: /(background|color)$/iu,
        date: /Date$/u,
      },
    },
  },
};

export default preview;
