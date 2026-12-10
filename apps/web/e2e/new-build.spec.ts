import AxeBuilder from "@axe-core/playwright";
import { type Page, expect, test } from "@playwright/test";

import { emptyFixtures } from "../scripts/fixtures.ts";
import { expectedRows } from "./expected.ts";

async function expectAxeClean(page: Page): Promise<void> {
  const { violations } = await new AxeBuilder({ page }).analyze();
  expect(violations.filter((v) => v.impact === "serious" || v.impact === "critical")).toEqual([]);
}

function escapeRegExp(text: string): string {
  return text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

async function pick(page: Page, name: RegExp): Promise<void> {
  await page
    .locator("label")
    .filter({ has: page.getByRole("radio", { name }) })
    .click();
}

test.describe("new build flow", () => {
  test("every step passes axe and Back keeps the choices", async ({ page }) => {
    await page.goto("./");
    await page.getByRole("link", { name: /^New build/ }).click();
    await expect(page.getByRole("heading", { level: 1, name: "Choose a class" })).toBeVisible();
    await expectAxeClean(page);

    await pick(page, /^Witch\./);
    await page.getByRole("button", { name: "Next: Ascendancy" }).click();
    await expect(
      page.getByRole("heading", { level: 1, name: "Choose an ascendancy" }),
    ).toBeVisible();
    await expectAxeClean(page);

    await pick(page, /^Infernalist\./);
    await page.getByRole("button", { name: "Next: Details" }).click();
    await expect(page.getByRole("textbox", { name: "Build name" })).toHaveValue(
      "Infernalist build",
    );
    await expectAxeClean(page);

    await page.getByRole("button", { name: "Back" }).click();
    await expect(page.getByRole("radio", { name: /^Infernalist\./ })).toBeChecked();
    await page.getByRole("button", { name: "Back" }).click();
    await expect(page.getByRole("radio", { name: /^Witch\./ })).toBeChecked();
  });

  for (const fixture of emptyFixtures().filter((f) => f.id.endsWith("-l1"))) {
    const className = (fixture.id.split("-")[1] ?? "").replace(/^./, (c) => c.toUpperCase());
    test(`a level 1 ${className} deciding later matches ${fixture.id}`, async ({ page }) => {
      const { rows } = expectedRows(fixture);
      await page.goto("./new/class");
      await pick(page, new RegExp(`^${className}\\.`));
      await page.getByRole("button", { name: "Next: Ascendancy" }).click();
      await pick(page, /^Decide later/);
      await page.getByRole("button", { name: "Next: Details" }).click();
      await page.getByRole("button", { name: "Create build" }).click();

      const sidebar = page.getByRole("complementary", { name: "Build stats" });
      for (const row of rows) {
        const value = sidebar.locator(`dt:text-is("${row.label}") ~ dd`).last();
        await expect(value, row.label).toHaveText(new RegExp(`^${escapeRegExp(row.value)}(, |$)`));
      }
    });
  }
});
