import { expect, test } from "@playwright/test";

import { type Fixture, SMOKE_FIXTURES, UNSUPPORTED_LINE } from "../../scripts/fixtures.ts";
import { expectedRows } from "../expected.ts";
import { expectStats, importCode } from "../importBuild.ts";
import { expectedCommit } from "./env.ts";

function smokeFixture(id: string): Fixture {
  const fixture = SMOKE_FIXTURES.find((f) => f.id === id);
  if (fixture === undefined) throw new Error(`no smoke fixture ${id}`);
  return fixture;
}

test.describe("deployed site", () => {
  test("serves the commit under test with the WASM engine", async ({ page }) => {
    await page.goto("./about");

    const main = page.getByRole("main");
    await expect(main).toContainText(`(${expectedCommit()}`);
    await expect(main).toContainText("WASM · ready");
  });

  test("a custom-mod fixture code calculates and matches its golden", async ({ page }) => {
    const { code, rows } = expectedRows(smokeFixture("custom-defences-monk-l50"));
    await importCode(page, code);

    await expectStats(page, rows);
  });

  test("an unsupported custom-mod line shows a diagnostic", async ({ page }) => {
    const { code } = expectedRows(smokeFixture("custom-defences-monk-l50-unsupported-line"));
    await importCode(page, code);

    const diagnostics = page.getByRole("region", { name: "Diagnostics" });
    await expect(diagnostics).toContainText(UNSUPPORTED_LINE);
    await diagnostics.getByRole("button", { name: "View all" }).click();
    await expect(diagnostics).toContainText("unparsed-mod");
  });
});
