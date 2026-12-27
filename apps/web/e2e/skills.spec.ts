import { type Page, expect, test } from "@playwright/test";

import { readGolden } from "../scripts/fixtures.ts";
import { expectAxeClean } from "./axe.ts";
import { importCode } from "./importBuild.ts";

const FIXTURE = {
  id: "port-attacks-integrated-efficiency-damage-mercenary-l50",
  golden: "port-attacks-integrated-efficiency-damage-mercenary-l50",
};

async function openSkills(page: Page): Promise<void> {
  await importCode(page, readGolden(FIXTURE).code);
  await page
    .getByRole("navigation", { name: "Build sections" })
    .getByRole("link", { name: "Skills" })
    .click();
  await expect(page.getByRole("heading", { level: 1, name: "Skills" })).toBeFocused();
}

function row(page: Page, name: RegExp) {
  return page.getByRole("list", { name: "Skill list" }).getByRole("button", { name });
}

test.describe("skills screen", () => {
  test("lists the imported skills with the main one and its supports, and passes axe", async ({
    page,
  }) => {
    await openSkills(page);

    await expect(row(page, /^Quarterstaff Strike \(main skill\) 1\/0 3 supports/)).toHaveAttribute(
      "aria-current",
      "true",
    );
    await expect(row(page, /^Falling Thunder 1\/0 3 supports/)).toBeVisible();
    const gems = page.getByRole("list", { name: "Gems" }).getByRole("listitem");
    await expect(gems).toHaveCount(4);
    await expect(gems.nth(1)).toContainText("Armour Break");
    await expectAxeClean(page);
  });

  test("at 390px the list and detail stack and pass axe", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await openSkills(page);

    await row(page, /^Falling Thunder/).click();
    const heading = page.getByRole("heading", { level: 2, name: "Falling Thunder" });
    await expect(heading).toBeFocused();
    await expect(heading).toBeInViewport();
    await expectAxeClean(page);
  });
});
