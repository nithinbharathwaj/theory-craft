import { type Page, expect, test } from "@playwright/test";
import { expectAxeClean } from "./axe.ts";

const NO_WEBGL2 = `(() => {
  const getContext = HTMLCanvasElement.prototype.getContext;
  HTMLCanvasElement.prototype.getContext = function (type, ...rest) {
    return type === "webgl2" ? null : getContext.call(this, type, ...rest);
  };
})()`;

async function openWitchTree(page: Page): Promise<void> {
  await page.goto("./new/details?class=witch&ascendancy=later&level=1");
  await page.getByRole("button", { name: "Create build" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Witch build" })).toBeFocused();

  await page.getByRole("link", { name: /Passive tree/ }).click();

  await expect(page).toHaveURL(/\/b\/[^/]+\/tree$/);
  await expect(page).toHaveTitle("Passive tree · theory-craft");
}

test.describe("passive tree", () => {
  test("a new build opens its tree from the overview and passes axe", async ({ page }) => {
    await openWitchTree(page);

    const tree = page.getByRole("application", { name: "Passive tree" });
    await expect(tree.locator("canvas")).toBeVisible();
    await expectAxeClean(page);
  });

  test("without WebGL 2 the allocated passives are listed and pass axe", async ({ page }) => {
    await page.addInitScript(NO_WEBGL2);
    await openWitchTree(page);

    await expect(
      page.getByText("This browser can't draw the passive tree because WebGL 2 is unavailable."),
    ).toBeVisible();
    await expect(page.getByRole("application", { name: "Passive tree" })).toHaveCount(0);
    const list = page.getByRole("region", { name: "Allocated passives" });
    await expect(
      list.getByRole("region", { name: "Class start" }).getByRole("listitem"),
    ).toHaveCount(1);
    await expectAxeClean(page);
  });
});
