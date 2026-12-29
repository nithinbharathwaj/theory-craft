import { expect, test } from "@playwright/test";

import { expectEngineReady } from "./importBuild.ts";

const CONTROLLED = `navigator.serviceWorker.ready.then(() =>
  navigator.serviceWorker.controller ??
  new Promise((resolve) => {
    navigator.serviceWorker.addEventListener("controllerchange", resolve, { once: true });
  })).then(() => true)`;

test.use({ serviceWorkers: "allow" });

test.describe("offline app", () => {
  test("reloads, deep-links and starts the engine from the cache once offline", async ({
    page,
    context,
  }) => {
    await page.goto("./");
    await page.evaluate(CONTROLLED);
    await expectEngineReady(page);

    await context.setOffline(true);
    await page.reload();

    await expect(page.getByRole("heading", { level: 1, name: "Plan your build" })).toBeVisible();
    await expectEngineReady(page);
    await expect(page.getByRole("contentinfo")).toContainText("Offline");
    const iconType = await page.evaluate(async () =>
      (await fetch("icons/icon-192.png")).headers.get("content-type"),
    );
    expect(iconType).toBe("image/png");

    await page.goto("./about");
    await expect(page.getByRole("heading", { level: 1, name: "About theory-craft" })).toBeVisible();
  });
});
