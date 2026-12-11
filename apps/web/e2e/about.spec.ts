import { expect, test } from "@playwright/test";

import { SMOKE_FIXTURES, readGolden } from "../scripts/fixtures.ts";
import { DISCLAIMER } from "../src/lib/project.ts";
import { SUPPORT_URL } from "./env.ts";
import { expectAxeClean } from "./axe.ts";

test.describe("about page", () => {
  test("states the disclaimer verbatim and passes axe", async ({ page }) => {
    await page.goto("./about");

    await expect(page.getByRole("heading", { level: 1, name: "About theory-craft" })).toBeVisible();
    await expect(page.getByRole("main").getByText(DISCLAIMER, { exact: true })).toBeVisible();
    await expectAxeClean(page);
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

  test("reports the WASM engine and the data it loaded", async ({ page }) => {
    const [fixture] = SMOKE_FIXTURES;
    if (fixture === undefined) throw new Error("no smoke fixtures");
    const { pobCommit, treeVersion } = readGolden(fixture);
    await page.goto("./about");

    const main = page.getByRole("main");
    await expect(main).toContainText("WASM · ready");
    await expect(main).toContainText(
      `Path of Building PoE2 ${pobCommit.slice(0, 8)} · tree ${treeVersion}`,
    );
  });

  test("keeps Path of Exile 2 out of the top bar", async ({ page }) => {
    await page.goto("./about");

    await expect(page.getByRole("banner")).not.toContainText("Path of Exile 2");
  });
});
