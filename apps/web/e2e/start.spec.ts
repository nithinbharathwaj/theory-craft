import AxeBuilder from "@axe-core/playwright";
import { expect, test } from "@playwright/test";

import { SMOKE_FIXTURES, readGolden } from "../scripts/fixtures.ts";

test.describe("start page", () => {
  test("offers New build and Import and passes axe", async ({ page }) => {
    await page.goto("./");

    await expect(page.getByRole("heading", { level: 1, name: "Plan your build" })).toBeVisible();
    await expect(page.getByRole("link", { name: /^New build/ })).toHaveAttribute(
      "href",
      /\/new\/class$/,
    );
    await expect(page.getByRole("button", { name: /^Monk Level 50/ })).toBeVisible();
    const { violations } = await new AxeBuilder({ page }).analyze();
    expect(violations.filter((v) => v.impact === "serious" || v.impact === "critical")).toEqual([]);
  });

  test("a pasted build code lands on Import with the format caption", async ({ page }) => {
    const fixture = SMOKE_FIXTURES[0];
    if (fixture === undefined) throw new Error("no smoke fixture");
    const { code } = readGolden(fixture);
    await page.goto("./");
    await expect(page.getByRole("button", { name: /^Monk Level 50/ })).toBeVisible();

    await page.evaluate(`(() => {
      const data = new DataTransfer();
      data.setData("text/plain", ${JSON.stringify(code)});
      document.body.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true }));
    })()`);

    await expect(page).toHaveURL(/\/import$/);
    await expect(page.getByLabel("Build code or XML")).toHaveValue(code);
    await expect(page.getByText("Path of Building code detected")).toBeVisible();
  });
});
