import babel from "@rolldown/plugin-babel";
import { defineConfig } from "vitest/config";

export default defineConfig({
  plugins: [babel({ include: /\.[jt]sx?$/, plugins: ["relay"] })],
  test: {
    include: ["src/**/*.test.ts"],
  },
});
