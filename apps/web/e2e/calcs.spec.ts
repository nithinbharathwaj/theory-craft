import { type Page, expect, test } from "@playwright/test";

import { readGolden } from "../scripts/fixtures.ts";
import { expectAxeClean } from "./axe.ts";
import { importCode } from "./importBuild.ts";

const FIXTURE = { id: "str-life-mercenary-l50", golden: "str-life-mercenary-l50" };

const STATS = [
  ["Life", "Total Life"],
  ["Mana", "Total Mana"],
  ["Str", "Strength"],
] as const;

function parse(total: string): number {
  return Number(total.replace("−", "-").replace(/[+,%×]/g, ""));
}

async function sectionTotals(page: Page): Promise<ReadonlyMap<string, number>> {
  const panel = page.getByRole("main").getByRole("region");
  await expect(panel.getByRole("table").first()).toBeVisible();
  const captions = await panel.locator("caption").allTextContents();
  return new Map(
    captions.map((caption) => {
      const [title = "", total = ""] = caption.split(", total ");
      return [title, parse(total)];
    }),
  );
}

function fromTotals(totals: ReadonlyMap<string, number>): number {
  const base = (totals.get("Base") ?? 0) + (totals.get("Flat") ?? 0);
  const inc = totals.get("Increased and reduced") ?? 0;
  const more = totals.get("More and less") ?? 1;
  return totals.get("Override") ?? base * (1 + inc / 100) * more;
}

test.describe("calcs", () => {
  test("the Breakdown link opens the fire resistance breakdown and passes axe", async ({
    page,
  }) => {
    const { code } = readGolden(FIXTURE);
    await importCode(page, code);

    await page.getByRole("link", { name: "Breakdown" }).click();

    await expect(page).toHaveURL(/\/calcs\?stat=FireResist$/);
    await expect(page.getByRole("heading", { level: 2, name: "Fire Resistance" })).toBeVisible();
    await expect(page.getByRole("table").first()).toBeVisible();
    await expectAxeClean(page);
  });

  test("the section totals of three stats reproduce their golden values", async ({ page }) => {
    const { code, output } = readGolden(FIXTURE);
    await importCode(page, code);
    await page.getByRole("link", { name: "Breakdown" }).click();

    for (const [key, label] of STATS) {
      await page
        .getByRole("navigation", { name: "Stats" })
        .getByRole("link", { name: new RegExp(`^${label}`) })
        .first()
        .click();
      await expect(page).toHaveURL(new RegExp(`stat=${key}$`));
      await expect(page.getByRole("heading", { level: 2, name: label })).toBeVisible();
      const totals = await sectionTotals(page);
      expect(Math.round(fromTotals(totals)), key).toBe(output[key]);
    }
  });
});
