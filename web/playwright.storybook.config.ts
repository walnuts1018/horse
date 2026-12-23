import { defineConfig } from "@playwright/test";

const baseURL = "http://127.0.0.1:6006";

export default defineConfig({
  testDir: ".storybook/tests",
  timeout: 90_000,
  workers: 2,
  reporter: "list",
  use: {
    baseURL,
    browserName: "chromium",
    launchOptions: { channel: "chromium" },
  },
  projects: [
    { name: "320px", use: { viewport: { width: 320, height: 700 }, hasTouch: true } },
    { name: "390px", use: { viewport: { width: 390, height: 820 }, hasTouch: true } },
    {
      name: "1280px",
      testMatch: [
        "**/spending-analysis-layout.spec.ts",
        "**/home-layout.spec.ts",
        "**/form-layout.spec.ts",
        "**/settings-categories.spec.ts",
        "**/ledger-layout.spec.ts",
        "**/observation-linker.spec.ts",
      ],
      use: { viewport: { width: 1280, height: 900 } },
    },
  ],
  webServer: {
    command:
      "./node_modules/.bin/vite preview --config .storybook/vite.config.ts --outDir .storybook-static --host 127.0.0.1 --port 6006 --strictPort",
    url: `${baseURL}/index.json`,
    reuseExistingServer: false,
  },
});
