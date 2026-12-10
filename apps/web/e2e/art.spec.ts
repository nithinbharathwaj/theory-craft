import { expect, test } from "@playwright/test";
import { z } from "zod";

const ManifestSchema = z.object({
  items: z.record(z.string(), z.object({ medallion: z.record(z.string(), z.string()) })),
});

test.describe("built class art", () => {
  test.skip(process.env.TC_EXPECT_ART !== "1", "runs after pnpm art, with TC_EXPECT_ART=1");

  test("the app loads the built manifest and its files are served", async ({ page }) => {
    const manifestResponse = page.waitForResponse((response) =>
      /\/art\/pob-[0-9a-f]{8}\/manifest\.json$/.test(response.url()),
    );
    await page.goto("./");
    const response = await manifestResponse;
    expect(response.status()).toBe(200);

    const manifest = ManifestSchema.parse(await response.json());
    const medallion = manifest.items["class:Witch"]?.medallion["96"];
    if (medallion === undefined) throw new Error("the manifest has no Witch medallion");
    const image = await page.request.get(new URL(medallion, response.url()).href);
    expect(image.status()).toBe(200);
    expect(image.headers()["content-type"]).toBe("image/webp");
  });

  test("the Start screen shows the class medallions from the built art", async ({ page }) => {
    await page.goto("./");
    const medallion = page
      .getByRole("link", { name: /^New build/ })
      .locator('img[src*="/art/pob-"]')
      .first();

    await expect(medallion).toBeAttached();
    await expect(medallion).toHaveJSProperty("complete", true);
    await expect
      .poll(() =>
        medallion.evaluate((image: { readonly naturalWidth: number }) => image.naturalWidth),
      )
      .toBeGreaterThan(0);
  });
});
