import { defineConfig, devices } from "@playwright/test";
import { deployedUrl } from "./e2e/deployed/env.ts";

export default defineConfig({
  testDir: "e2e/deployed",
  forbidOnly: process.env.CI !== undefined,
  reporter: process.env.CI === undefined ? "list" : [["list"], ["github"]],
  use: {
    ...devices["Desktop Chrome"],
    baseURL: deployedUrl(),
    viewport: { width: 1440, height: 900 },
    reducedMotion: "reduce",
    colorScheme: "dark",
    trace: "retain-on-failure",
  },
});
