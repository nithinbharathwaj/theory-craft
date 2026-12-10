import AxeBuilder from "@axe-core/playwright";
import { expect, test } from "@playwright/test";

import { DISCLAIMER } from "../src/lib/project.ts";
import { SUPPORT_URL } from "./env.ts";

test.describe("about page", () => {
  test("states the disclaimer verbatim and passes axe", async ({ page }) => {
    await page.goto("./about");

    await expect(page.getByRole("heading", { level: 1, name: "About theory-craft" })).toBeVisible();
    await expect(page.getByRole("main").getByText(DISCLAIMER, { exact: true })).toBeVisible();
    const { violations } = await new AxeBuilder({ page }).analyze();
    expect(violations.filter((v) => v.impact === "serious" || v.impact === "critical")).toEqual([]);
  });

  test("has one support link in the page and one in the footer", async ({ page }) => {
    await page.goto("./about");

    for (const region of [page.getByRole("main"), page.getByRole("contentinfo")]) {
      const links = region.getByRole("link", { name: /^Support the project/ });
      await expect(links).toHaveCount(1);
      await expect(links).toHaveAttribute("href", SUPPORT_URL);
      await expect(links).toHaveAttribute("rel", "noopener noreferrer");
    }
  });

  test("keeps Path of Exile 2 out of the top bar", async ({ page }) => {
    await page.goto("./about");

    await expect(page.getByRole("banner")).not.toContainText("Path of Exile 2");
  });
});
