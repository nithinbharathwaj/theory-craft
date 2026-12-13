import { type Page, expect } from "@playwright/test";

import type { ExpectedRow } from "./expected.ts";

function escapeRegExp(text: string): string {
  return text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

export interface EngineWait {
  readonly engineLoadTimeout?: number;
}

export async function expectEngineReady(page: Page, wait: EngineWait = {}): Promise<void> {
  const status = page.getByRole("contentinfo").getByRole("status");
  const settled = wait.engineLoadTimeout === undefined ? {} : { timeout: wait.engineLoadTimeout };
  await expect(status).toHaveText(/^Engine /, settled);
  await expect(status).toHaveText("Engine ready");
}

export async function importCode(page: Page, code: string, wait: EngineWait = {}): Promise<void> {
  await page.goto("./import");
  await expectEngineReady(page, wait);
  await page.getByLabel("Build code or XML").fill(code);
  await expect(page.getByText("Path of Building code detected")).toBeVisible();
  await page.getByRole("button", { name: "Import build" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Imported build" })).toBeVisible();
}

export async function expectStats(page: Page, rows: readonly ExpectedRow[]): Promise<void> {
  const sidebar = page.getByRole("complementary", { name: "Build stats" });
  for (const row of rows) {
    const value = sidebar.locator(`dt:text-is("${row.label}") ~ dd`).last();
    await expect(value, row.label).toHaveText(new RegExp(`^${escapeRegExp(row.value)}(, |$)`));
  }
}
