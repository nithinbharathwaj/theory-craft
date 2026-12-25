import { expect, test } from "@playwright/test";

import { HISTORY_URL } from "../src/features/scoreboard/loadHistory.ts";
import { scoreLine } from "../src/features/scoreboard/testScores.ts";
import { expectAxeClean } from "./axe.ts";

const HISTORY = [
  scoreLine("a", [["oracle", "L4", 10, 40]]),
  scoreLine("b", [
    ["oracle", "L4", 30, 40],
    ["parser", "L4", 2, 2],
  ]),
].join("\n");

test.describe("scoreboard page", () => {
  test("charts the history and passes axe", async ({ page }) => {
    await page.route(HISTORY_URL, (route) => route.fulfill({ status: 200, body: HISTORY }));
    await page.goto("./scoreboard");

    await expect(page.getByRole("heading", { level: 1, name: "Parity scoreboard" })).toBeVisible();
    await expect(page.getByRole("region", { name: "Oracle · L4" })).toContainText("75% of 40");
    await expectAxeClean(page);
  });

  test("says when no score is published yet", async ({ page }) => {
    await page.route(HISTORY_URL, (route) => route.fulfill({ status: 404 }));
    await page.goto("./scoreboard");

    await expect(page.getByText("No scores yet")).toBeVisible();
    await expectAxeClean(page);
  });
});
