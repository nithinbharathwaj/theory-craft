import { expect, test } from "@playwright/test";

import { type Fixture, SMOKE_FIXTURES, UNSUPPORTED_LINE } from "../../scripts/fixtures.ts";
import { RELEASE_INDEX, type ReleaseFiles, ReleaseSchema, sha256 } from "../../scripts/release.ts";
import { DEFAULT_LOAD_TIMEOUT_MS } from "../../src/engine/client.ts";
import { expectedRows } from "../expected.ts";
import { type EngineWait, expectEngineReady, expectStats, importCode } from "../importBuild.ts";
import { deployedUrl, expectedCommit, siteUrl } from "./env.ts";

const DATA_MANIFEST = /^data\/pob-[0-9a-f]{8}-[0-9a-f]{12}\/manifest\.json$/;
const ASSET_MANIFEST = /^assets\/pob-[0-9a-f]{8}-[0-9a-f]{12}\/assets-manifest\.json$/;

function manifests(files: Readonly<ReleaseFiles>): [path: string, sha256: string][] {
  return Object.entries(files).filter(
    ([path]) => DATA_MANIFEST.test(path) || ASSET_MANIFEST.test(path),
  );
}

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

  test("is deployed at the URL the build kept the previous release from", () => {
    const site = siteUrl();
    test.skip(
      site === undefined && process.env.CI === undefined,
      "TC_SITE_URL is unset outside CI",
    );

    expect(site, "TC_SITE_URL").toBe(deployedUrl());
  });

  test("serves this release's and the previous release's versioned data and assets", async ({
    request,
  }) => {
    const index = await request.get(`./${RELEASE_INDEX}`);
    expect(index.status(), RELEASE_INDEX).toBe(200);
    const release = ReleaseSchema.parse(await index.json());
    expect(release.commit.slice(0, 8)).toBe(expectedCommit());
    const own = manifests(release.files);
    expect(own.filter(([path]) => DATA_MANIFEST.test(path))).toHaveLength(1);
    expect(own.filter(([path]) => ASSET_MANIFEST.test(path))).toHaveLength(1);

    for (const [path, hash] of [...own, ...manifests(release.previous?.files ?? {})]) {
      const response = await request.get(`./${path}`);
      expect(response.status(), path).toBe(200);
      expect(sha256(await response.body()), path).toBe(hash);
    }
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
