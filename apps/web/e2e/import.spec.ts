import { type Page, expect, test } from "@playwright/test";

import { SMOKE_FIXTURES, UNSUPPORTED_LINE } from "../scripts/fixtures.ts";
import { expectedRows } from "./expected.ts";
import { expectAxeClean } from "./axe.ts";

function escapeRegExp(text: string): string {
  return text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

async function importCode(page: Page, code: string): Promise<void> {
  await page.goto("./import");
  await page.getByLabel("Build code or XML").fill(code);
  await expect(page.getByText("Path of Building code detected")).toBeVisible();
  await page.getByRole("button", { name: "Import build" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Imported build" })).toBeVisible();
}

test.describe("import page", () => {
  test("shows the limited import support notice and passes axe", async ({ page }) => {
    await page.goto("./import");

    await expect(page.getByRole("heading", { level: 1, name: "Import a build" })).toBeVisible();
    await expect(page.getByText("Early version")).toBeVisible();
    await expectAxeClean(page);
  });

  test("an undecodable code shows the not-decodable error", async ({ page }) => {
    await page.goto("./import");
    await page.getByLabel("Build code or XML").fill("not a build code!");
    await page.getByRole("button", { name: "Import build" }).click();

    await expect(page.getByRole("main").getByRole("alert")).toContainText(
      "This doesn't look like a Path of Building code.",
    );
  });

  test("an example build imports and lists its unparsed modifier", async ({ page }) => {
    await page.goto("./import");
    await page.getByRole("button", { name: "Try an example" }).click();
    await page.getByRole("menuitem", { name: "Monk, level 50, custom modifiers" }).click();

    const diagnostics = page.getByRole("region", { name: "Diagnostics" });
    await expect(diagnostics).toContainText(UNSUPPORTED_LINE);
    await diagnostics.getByRole("button", { name: "View all" }).click();
    await expect(diagnostics).toContainText("unparsed-mod");
    await expect(page.getByRole("complementary", { name: "Build stats" })).toContainText(
      "Limited support",
    );
    await expectAxeClean(page);
  });
});

test.describe("stats sidebar matches the goldens", () => {
  for (const fixture of SMOKE_FIXTURES) {
    test(fixture.id, async ({ page }) => {
      const { code, rows } = expectedRows(fixture);
      await importCode(page, code);
      const sidebar = page.getByRole("complementary", { name: "Build stats" });

      for (const row of rows) {
        const value = sidebar.locator(`dt:text-is("${row.label}") ~ dd`).last();
        await expect(value, row.label).toHaveText(new RegExp(`^${escapeRegExp(row.value)}(, |$)`));
      }
    });
  }
});
