import { type Page, expect, test } from "@playwright/test";

import { SMOKE_FIXTURES, decodeBuildCode, readGolden } from "../scripts/fixtures.ts";
import { expectAxeClean } from "./axe.ts";
import { expectedRows } from "./expected.ts";
import { expectEngineReady, expectStats, importCode } from "./importBuild.ts";

const [FIXTURE] = SMOKE_FIXTURES;
if (FIXTURE === undefined) throw new Error("no smoke fixtures");

function toasts(page: Page) {
  return page.getByRole("region", { name: "Notifications" }).getByRole("listitem");
}

async function exportedCode(page: Page): Promise<string> {
  await page.getByRole("button", { name: "Export" }).click();
  await expect(toasts(page)).toContainText("Build code copied");
  const code: unknown = await page.evaluate("navigator.clipboard.readText()");
  if (typeof code !== "string") throw new Error("the clipboard holds no text");
  return code;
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
    const { xml } = readGolden(FIXTURE);
    await page.goto("./import");
    await expectEngineReady(page);
    await page.getByLabel("Build code or XML").fill(xml);
    await expect(page.getByText("XML detected")).toBeVisible();
    await page.getByRole("button", { name: "Import build" }).click();
    await expect(page.getByRole("heading", { level: 1, name: "Imported build" })).toBeVisible();

    const code = await exportedCode(page);

    expect(code).toMatch(/^eJ[A-Za-z0-9_-]+=*$/);
    expect(decodeBuildCode(code)).toBe(xml);
    await importCode(page, code);
    await expectStats(page, rows);
  });

  test("a Path of Building code reopened from the library exports unchanged", async ({
    page,
    context,
  }) => {
    await context.grantPermissions(["clipboard-read", "clipboard-write"]);
    const { code, rows } = expectedRows(FIXTURE);
    expect(code).toMatch(/^eN[A-Za-z0-9_-]+=*$/);
    await importCode(page, code);
    await page.reload();
    await expect(page.getByRole("heading", { level: 1, name: "Imported build" })).toBeVisible();

    expect(await exportedCode(page)).toBe(code);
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

  test("Start lists a saved build after a reload, passes axe, and deletes it after confirming", async ({
    page,
  }) => {
    await importCode(page, expectedRows(FIXTURE).code);
    await page.goto("./");
    await page.reload();

    const recent = page.getByRole("region", { name: "Recent builds" });
    await expect(recent.getByRole("link", { name: "Imported build" })).toBeVisible();
    await expect(page.getByText("This browser isn't letting us save builds")).toBeHidden();
    await expectAxeClean(page);

    const actions = recent.getByRole("button", { name: "Actions for Imported build" });
    const dialog = page.getByRole("dialog", { name: "Delete Imported build?" });
    const askToDelete = async () => {
      await actions.click();
      await recent.getByRole("menuitem", { name: "Delete…" }).click();
      await expect(dialog.getByRole("button", { name: "Cancel" })).toBeFocused();
    };
    await askToDelete();
    await expectAxeClean(page);
    await dialog.getByRole("button", { name: "Cancel" }).click();
    await expect(actions).toBeFocused();
    await askToDelete();
    await page.keyboard.press("Escape");
    await expect(dialog).toBeHidden();
    await expect(actions).toBeFocused();
    await askToDelete();
    await dialog.getByRole("button", { name: "Delete" }).click();

    await expect(recent).toBeHidden();
    await expect(page.getByRole("link", { name: /^New build/ })).toBeFocused();
    await page.reload();
    await expect(page.getByRole("heading", { level: 1, name: "Plan your build" })).toBeVisible();
    await expect(page.getByRole("region", { name: "Recent builds" })).toBeHidden();
  });

  test("a build id this browser has not saved goes to Start with a toast", async ({ page }) => {
    await page.goto("./b/unknown");

    await expect(page.getByRole("heading", { level: 1, name: "Plan your build" })).toBeVisible();
    await expect(toasts(page)).toContainText("That build isn't saved in this browser.");
  });
});
