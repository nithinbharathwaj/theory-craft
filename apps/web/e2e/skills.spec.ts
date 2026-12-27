import { type Page, expect, test } from "@playwright/test";

import { readGolden } from "../scripts/fixtures.ts";
import { expectAxeClean } from "./axe.ts";
import { expectEngineReady, importCode } from "./importBuild.ts";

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
    const gems = page.getByRole("list", { name: "Gems" }).getByRole("button");
    await expect(gems).toHaveCount(4);
    await expect(gems.nth(1)).toHaveAccessibleName("Support Armour Break (level 1, quality 0)");
    await expectAxeClean(page);
  });

  test("M sets the main skill, which is recalculated and saved", async ({ page }) => {
    await openSkills(page);

    await row(page, /^Quarterstaff Strike/).focus();
    await page.keyboard.press("ArrowDown");
    await expect(row(page, /^Falling Thunder/)).toBeFocused();
    await page.keyboard.press("m");

    await expect(row(page, /^Falling Thunder \(main skill\)/)).toBeVisible();
    await expectEngineReady(page);
    await page.reload();
    await expect(row(page, /^Falling Thunder \(main skill\)/)).toBeVisible();
  });

  test("Space turns a support off, and Undo turns it back on", async ({ page }) => {
    await openSkills(page);
    const shock = page.getByRole("button", { name: /^Support Shock \(/ });

    await shock.focus();
    await page.keyboard.press("Space");

    await expect(shock).toHaveAttribute("aria-pressed", "false");
    await expect(shock).toContainText("Off");
    const notice = page
      .getByRole("region", { name: "Notifications" })
      .getByRole("listitem")
      .filter({ hasText: "Shock turned off" });
    await expect(notice).toBeVisible();
    await expectAxeClean(page);
    await notice.getByRole("button", { name: "Undo" }).click();
    await expect(shock).toHaveAttribute("aria-pressed", "true");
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
