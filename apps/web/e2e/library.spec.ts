import { type Page, expect, test } from "@playwright/test";

import { SMOKE_FIXTURES, readGolden } from "../scripts/fixtures.ts";
import { expectedRows } from "./expected.ts";
import { expectEngineReady, expectStats, importCode } from "./importBuild.ts";

const [FIXTURE] = SMOKE_FIXTURES;
if (FIXTURE === undefined) throw new Error("no smoke fixtures");

function toasts(page: Page) {
  return page.getByRole("region", { name: "Notifications" }).getByRole("listitem");
}

test.describe("build library", () => {
  test("an imported build reopens from its URL after a reload", async ({ page }) => {
    const { code, rows } = expectedRows(FIXTURE);
    await importCode(page, code);
    await expect(page).toHaveURL(/\/b\/[^/]+$/);

    await page.reload();

    await expect(page.getByRole("heading", { level: 1, name: "Imported build" })).toBeVisible();
    await expectStats(page, rows);
  });

  test("the exported code of an XML import imports with the same stats", async ({
    page,
    context,
  }) => {
    await context.grantPermissions(["clipboard-read", "clipboard-write"]);
    const { rows } = expectedRows(FIXTURE);
    await page.goto("./import");
    await expectEngineReady(page);
    await page.getByLabel("Build code or XML").fill(readGolden(FIXTURE).xml);
    await expect(page.getByText("XML detected")).toBeVisible();
    await page.getByRole("button", { name: "Import build" }).click();
    await expect(page.getByRole("heading", { level: 1, name: "Imported build" })).toBeVisible();

    await page.getByRole("button", { name: "Export" }).click();
    await expect(toasts(page)).toContainText("Build code copied");
    const code: unknown = await page.evaluate("navigator.clipboard.readText()");

    if (typeof code !== "string") throw new Error("the clipboard holds no text");
    expect(code).toMatch(/^eJ[A-Za-z0-9_-]+=*$/);
    await importCode(page, code);
    await expectStats(page, rows);
  });

  test("a newer schema opened in another tab is not blocked by this tab", async ({ page }) => {
    await importCode(page, expectedRows(FIXTURE).code);

    const upgraded: unknown = await page.evaluate(`new Promise((resolve) => {
      const request = indexedDB.open("theory-craft", 2);
      request.onblocked = () => resolve("blocked");
      request.onsuccess = () => {
        request.result.close();
        resolve("opened");
      };
      request.onerror = () => resolve("failed");
    })`);

    expect(upgraded).toBe("opened");
  });

  test("a build id this browser has not saved goes to Start with a toast", async ({ page }) => {
    await page.goto("./b/unknown");

    await expect(page.getByRole("heading", { level: 1, name: "Plan your build" })).toBeVisible();
    await expect(toasts(page)).toContainText("That build isn't saved in this browser.");
  });
});
