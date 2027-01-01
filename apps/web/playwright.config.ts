import { defineConfig, devices } from "@playwright/test";
import { SUPPORT_URL } from "./e2e/env.ts";

const PORT = 4173;
const BASE_PATH = "/theory-craft/";

export default defineConfig({
  testDir: "e2e",
  testIgnore: "deployed/**",
  snapshotPathTemplate: "{testDir}/__screenshots__/{testFilePath}/{arg}{ext}",
  forbidOnly: process.env.CI !== undefined,
  reporter: "list",
  use: {
    baseURL: `http://127.0.0.1:${String(PORT)}${BASE_PATH}`,
    viewport: { width: 1440, height: 900 },
    deviceScaleFactor: 1,
    reducedMotion: "reduce",
    colorScheme: "dark",
    serviceWorkers: "block",
  },
  projects: [
    {
      name: "default",
      use: { ...devices["Desktop Chrome"], viewport: { width: 1440, height: 900 } },
    },
    {
      name: "forced-colors",
      use: {
        ...devices["Desktop Chrome"],
        viewport: { width: 1440, height: 900 },
        forcedColors: "active",
      },
    },
  ],
  webServer: {
    command: `pnpm build && pnpm preview --host 127.0.0.1 --port ${String(PORT)} --strictPort`,
    url: `http://127.0.0.1:${String(PORT)}${BASE_PATH}`,
    env: { TC_BASE_PATH: BASE_PATH, VITE_SUPPORT_URL: SUPPORT_URL },
    reuseExistingServer: process.env.CI === undefined,
    timeout: 120_000,
  },
});
