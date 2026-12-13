import { expect, test } from "@playwright/test";

import { type Fixture, SMOKE_FIXTURES, UNSUPPORTED_LINE } from "../../scripts/fixtures.ts";
import { DEFAULT_LOAD_TIMEOUT_MS } from "../../src/engine/client.ts";
import { expectedRows } from "../expected.ts";
import { type EngineWait, expectEngineReady, expectStats, importCode } from "../importBuild.ts";
import { expectedCommit } from "./env.ts";

const ENGINE_WAIT: EngineWait = { engineLoadTimeout: DEFAULT_LOAD_TIMEOUT_MS + 5_000 };

function smokeFixture(id: string): Fixture {
  const fixture = SMOKE_FIXTURES.find((f) => f.id === id);
  if (fixture === undefined) throw new Error(`no smoke fixture ${id}`);
  return fixture;
}

test.describe("deployed site", () => {
  test.describe.configure({ timeout: DEFAULT_LOAD_TIMEOUT_MS + 30_000 });

  test("serves the commit under test with the WASM engine", async ({ page }) => {
    await page.goto("./about");
    await expectEngineReady(page, ENGINE_WAIT);

    const main = page.getByRole("main");
    await expect(main).toContainText(`(${expectedCommit()}`);
    await expect(main).toContainText("WASM · ready");
  });

  test("a custom-mod fixture code calculates and matches its golden", async ({ page }) => {
    const { code, rows } = expectedRows(smokeFixture("custom-defences-monk-l50"));
    await importCode(page, code, ENGINE_WAIT);

    await expectStats(page, rows);
  });

  test("an unsupported custom-mod line shows a diagnostic", async ({ page }) => {
    const { code } = expectedRows(smokeFixture("custom-defences-monk-l50-unsupported-line"));
    await importCode(page, code, ENGINE_WAIT);

    const diagnostics = page.getByRole("region", { name: "Diagnostics" });
    await expect(diagnostics).toContainText(UNSUPPORTED_LINE);
    await diagnostics.getByRole("button", { name: "View all" }).click();
    await expect(diagnostics).toContainText("unparsed-mod");
  });
});
