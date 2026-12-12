import { type Page, expect, test } from "@playwright/test";

import { readClasses } from "../scripts/classData.ts";
import { emptyFixtures, readGolden } from "../scripts/fixtures.ts";
import { slug } from "../src/features/new-build/flowState.ts";
import { expectedRows } from "./expected.ts";
import { expectAxeClean } from "./axe.ts";

async function expectRows(
  page: Page,
  rows: ReturnType<typeof expectedRows>["rows"],
): Promise<void> {
  const sidebar = page.getByRole("complementary", { name: "Build stats" });
  for (const row of rows) {
    const value = sidebar.locator(`dt:text-is("${row.label}") ~ dd`).last();
    await expect(value, row.label).toHaveText(new RegExp(`^${escapeRegExp(row.value)}(, |$)`));
  }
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

  for (const width of [1440, 390]) {
    test(`at ${String(width)}px the notifications sit above the step actions`, async ({ page }) => {
      await page.setViewportSize({ width, height: 844 });
      await page.goto("./new/class");
      await expect(page.getByRole("heading", { level: 1, name: "Choose a class" })).toBeVisible();

      const footer = await page.getByRole("group", { name: "Step actions" }).boundingBox();
      const region = await page.getByRole("region", { name: "Notifications" }).boundingBox();
      if (footer === null || region === null) throw new Error("missing layout boxes");
      expect(region.y + region.height).toBeLessThanOrEqual(footer.y);
    });
  }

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

      await expectRows(page, rows);
    });

    test(`a level 1 ${className} with each ascendancy matches ${fixture.id}`, async ({ page }) => {
      const { rows } = expectedRows(fixture);
      const chosen = readClasses(readGolden(fixture).pobCommit).find((c) => c.name === className);
      if (chosen === undefined) throw new Error(`no class ${className} in the data`);
      for (const ascendancy of chosen.ascendancies) {
        await page.goto(
          `./new/details?class=${slug(className)}&ascendancy=${slug(ascendancy.name)}&level=1`,
        );
        const name = `${ascendancy.name} build`;
        await expect(page.getByRole("textbox", { name: "Build name" })).toHaveValue(name);
        await page.getByRole("button", { name: "Create build" }).click();
        await expect(page.getByRole("heading", { level: 1, name })).toBeFocused();
        await expect(page.getByRole("list", { name: "Character" })).toContainText(ascendancy.name);
        await expectRows(page, rows);
      }
    });
  }
});
