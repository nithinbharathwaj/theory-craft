import { type Page, expect, test } from "@playwright/test";

import { expectAxeClean } from "./axe.ts";

async function createWitch(page: Page): Promise<void> {
  await page.goto("./new/details?class=witch&ascendancy=later&level=1");
  await expect(page.getByRole("textbox", { name: "Build name" })).toHaveValue("Witch build");
  await page.getByRole("button", { name: "Create build" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Witch build" })).toBeFocused();
}

test.describe("app shell", () => {
  test("a build section not built yet says so and passes axe", async ({ page }) => {
    await createWitch(page);

    await page
      .getByRole("navigation", { name: "Build sections" })
      .getByRole("link", { name: "Skills" })
      .click();

    await expect(page).toHaveURL(/\/b\/[^/]+\/skills$/);
    await expect(page.getByRole("heading", { level: 1, name: "Skills" })).toBeFocused();
    await expect(page.getByText("Coming in a later version")).toBeVisible();
    await expect(page.getByRole("link", { name: "Skills" })).toHaveAttribute(
      "aria-current",
      "page",
    );
    await expectAxeClean(page);
  });

  test("g then a section key navigates, and ? lists the shortcuts", async ({ page }) => {
    await createWitch(page);

    await page.keyboard.press("g");
    await page.keyboard.press("o");
    await expect(page).toHaveURL(/\/b\/[^/]+\/config$/);
    await expect(page.getByRole("heading", { level: 1, name: "Configuration" })).toBeFocused();

    await page.keyboard.press("?");
    const dialog = page.getByRole("dialog", { name: "Keyboard shortcuts" });
    await expect(dialog).toBeVisible();
    await expectAxeClean(page);
    await page.keyboard.press("Escape");
    await expect(dialog).toBeHidden();
  });
});
