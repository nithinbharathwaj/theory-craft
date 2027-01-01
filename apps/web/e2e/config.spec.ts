import { type Page, expect, test } from "@playwright/test";

import { expectAxeClean } from "./axe.ts";

async function openWitchConfig(page: Page): Promise<void> {
  await page.goto("./new/details?class=witch&ascendancy=later&level=1");
  await expect(page.getByRole("textbox", { name: "Build name" })).toHaveValue("Witch build");
  await page.getByRole("button", { name: "Create build" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Witch build" })).toBeFocused();
  await page
    .getByRole("navigation", { name: "Build sections" })
    .getByRole("link", { name: "Config" })
    .click();
  await expect(page).toHaveURL(/\/b\/[^/]+\/config$/);
  await expect(page.getByRole("heading", { level: 1, name: "Configuration" })).toBeFocused();
  await expect(page.getByRole("button", { name: "General" })).toBeVisible();
}

function fireResistance(page: Page) {
  return page
    .getByRole("complementary", { name: "Build stats" })
    .locator('dt:text-is("Fire Resistance") ~ dd')
    .last();
}

test.describe("config screen", () => {
  test("shows the options from the data at their defaults and passes axe", async ({ page }) => {
    await openWitchConfig(page);

    await expect(page.getByText("Coming in a later version")).toBeHidden();
    await expect(page.getByText("All options at their defaults")).toBeVisible();
    await expect(page.getByRole("combobox", { name: "Elemental Resistance penalty:" })).toHaveValue(
      "6",
    );
    await expect(page.getByRole("button", { name: "Enemy stats" })).toBeVisible();
    await expectAxeClean(page);
  });

  test("a changed option recalculates the stats and is saved with the build", async ({ page }) => {
    await openWitchConfig(page);
    const before = await fireResistance(page).textContent();

    await page
      .getByRole("combobox", { name: "Elemental Resistance penalty:" })
      .selectOption({ label: "Act 1 (0%)" });

    await expect(page.getByText("1 option changed from the defaults")).toBeVisible();
    await expect(fireResistance(page)).not.toHaveText(before ?? "");
    const after = await fireResistance(page).textContent();
    await page.reload();
    await expect(page.getByRole("combobox", { name: "Elemental Resistance penalty:" })).toHaveValue(
      "0",
    );
    await expect(fireResistance(page)).toHaveText(after ?? "");
    await expect(page.getByText("changed from the default", { exact: true })).toHaveCount(1);
    await expectAxeClean(page);

    await page.getByRole("button", { name: "Reset to default (Endgame (-60%))" }).click();
    await expect(page.getByText("All options at their defaults")).toBeVisible();
    await expect(fireResistance(page)).toHaveText(before ?? "");
  });

  test("an out-of-range number shows an error and is not applied", async ({ page }) => {
    await openWitchConfig(page);
    const level = page.getByRole("textbox", { name: "Enemy Level:" });

    await level.fill("-5");

    await expect(level).toHaveAttribute("aria-invalid", "true");
    await expect(page.getByText("Enter a whole number from 0 to 9999999.")).toBeVisible();
    await expect(page.getByText("All options at their defaults")).toBeVisible();
    await expectAxeClean(page);
  });

  test("search finds options whose relevance is unknown, and says when none match", async ({
    page,
  }) => {
    await openWitchConfig(page);

    await page.getByRole("searchbox", { name: "Find an option" }).fill("shocked");

    await expect(page.getByRole("checkbox", { name: "Are you Shocked?" })).toBeVisible();
    await expect(page.getByRole("checkbox", { name: "Is the enemy Shocked?" })).toBeVisible();
    await page.getByRole("checkbox", { name: "Show all options" }).check();
    await expectAxeClean(page);

    await page.getByRole("searchbox", { name: "Find an option" }).fill("no such option");
    await expect(page.getByText("No options match “no such option”.")).toBeVisible();
  });
});
