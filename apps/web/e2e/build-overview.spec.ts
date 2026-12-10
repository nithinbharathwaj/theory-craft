import AxeBuilder from "@axe-core/playwright";
import { type Page, expect, test } from "@playwright/test";

async function expectAxeClean(page: Page): Promise<void> {
  const { violations } = await new AxeBuilder({ page }).analyze();
  expect(violations.filter((v) => v.impact === "serious" || v.impact === "critical")).toEqual([]);
}

async function createWitch(page: Page): Promise<void> {
  await page.goto("./new/details?class=witch&ascendancy=later&level=1");
  await expect(page.getByRole("textbox", { name: "Build name" })).toHaveValue("Witch build");
  await page.getByRole("button", { name: "Create build" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Witch build" })).toBeFocused();
}

function tile(page: Page, name: string) {
  return page.getByRole("main").getByRole("region", { name, exact: true });
}

test.describe("build overview", () => {
  test("a new build shows its identity and tiles and passes axe", async ({ page }) => {
    await createWitch(page);

    await expect(page).toHaveTitle("Witch build · theory-craft");
    await expect(page.getByRole("list", { name: "Character" })).toHaveText(
      /Witch\s*No ascendancy\s*Level 1/,
    );
    await expect(page.getByRole("button", { name: "Edit character" })).toHaveAttribute(
      "aria-disabled",
      "true",
    );
    await expect(tile(page, "Resistances")).toContainText("0 of 4 at cap");
    await expect(tile(page, "Diagnostics")).toContainText("No problems found");
    await expect(tile(page, "Pools")).toBeHidden();
    await expectAxeClean(page);
  });

  test("an imported build disables Edit character and passes axe", async ({ page }) => {
    await page.goto("./import");
    await page.getByRole("button", { name: "Try an example" }).click();
    await page.getByRole("menuitem", { name: "Monk, level 50, custom modifiers" }).click();

    await expect(page.getByRole("heading", { level: 1, name: "Imported build" })).toBeVisible();
    await expect(page.getByRole("button", { name: "Edit character" })).toHaveAttribute(
      "aria-disabled",
      "true",
    );
    await expect(tile(page, "Diagnostics")).toContainText("1 warning");
    await expectAxeClean(page);
  });

  for (const width of [900, 390]) {
    test(`at ${String(width)}px the stats come first as a collapsed disclosure`, async ({
      page,
    }) => {
      await page.setViewportSize({ width, height: 844 });
      await createWitch(page);

      await expect(page.getByRole("heading", { level: 1, name: "Witch build" })).toBeInViewport();
      await expect(tile(page, "Pools")).toBeVisible();
      const toggle = page.getByRole("button", { name: "Stats" });
      await expect(toggle).toHaveAttribute("aria-expanded", "false");

      const identity = tile(page, "Witch build");
      await page.getByRole("link", { name: "theory-craft" }).focus();
      const before: string[] = [];
      for (let step = 0; step < 20; step += 1) {
        await page.keyboard.press("Tab");
        const focused = page.locator(":focus");
        const name = ((await focused.textContent()) ?? "").trim();
        if (name.includes("Edit character")) break;
        const box = await focused.boundingBox();
        const top = await identity.boundingBox();
        if (box === null || top === null) throw new Error("missing focus boxes");
        expect(box.y + box.height, `${name} is drawn above the bento`).toBeLessThanOrEqual(top.y);
        before.push(name);
      }
      expect(before).toContain("Stats");
      await expect(page.getByRole("button", { name: "Edit character" })).toBeFocused();

      await toggle.click();
      await expect(toggle).toHaveAttribute("aria-expanded", "true");
      const stats = page.getByRole("complementary", { name: "Build stats" });
      await expect(stats.getByText("Total Life")).toBeVisible();
      await identity.scrollIntoViewIfNeeded();
      const aside = await stats.boundingBox();
      const tileBox = await identity.boundingBox();
      if (aside === null || tileBox === null) throw new Error("missing layout boxes");
      expect(aside.y + aside.height).toBeLessThanOrEqual(tileBox.y);
      await expectAxeClean(page);
    });
  }
});
