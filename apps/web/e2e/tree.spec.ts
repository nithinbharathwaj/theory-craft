import { expect, test } from "@playwright/test";

test.describe("passive tree", () => {
  test("a new build opens its tree from the overview", async ({ page }) => {
    await page.goto("./new/details?class=witch&ascendancy=later&level=1");
    await page.getByRole("button", { name: "Create build" }).click();
    await expect(page.getByRole("heading", { level: 1, name: "Witch build" })).toBeFocused();

    await page.getByRole("link", { name: /Passive tree/ }).click();

    await expect(page).toHaveURL(/\/b\/[^/]+\/tree$/);
    await expect(page).toHaveTitle("Passive tree · theory-craft");
    const tree = page.getByRole("application", { name: "Passive tree" });
    await expect(tree.locator("canvas")).toBeVisible();
  });
});
