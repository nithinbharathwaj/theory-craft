import { readFileSync } from "node:fs";

import { type Page, expect, test } from "@playwright/test";
import { z } from "zod";

import { PlannerImportSchema } from "../src/engine/contract.ts";
import { reviewPlanner } from "../src/features/import/plannerReview.ts";
import { expectAxeClean } from "./axe.ts";
import { expectEngineReady } from "./importBuild.ts";

const VISUAL = process.env.TC_VISUAL === "1";
const SAMPLES = new URL("../../../crates/wasm/tests/samples/", import.meta.url);
const DUELIST_FILE = "planner-duelist.build";
const DUELIST = readFileSync(new URL(DUELIST_FILE, SAMPLES));
const DUELIST_XML = readFileSync(new URL("planner-duelist.xml", SAMPLES), "utf8");
const DUELIST_IMPORT = PlannerImportSchema.parse(
  JSON.parse(readFileSync(new URL("planner-import-duelist.json", SAMPLES), "utf8")),
);

interface PlannerFile {
  readonly name: string;
  readonly mimeType: string;
  readonly buffer: Buffer;
}

const file = (name: string, content: string | Buffer): PlannerFile => ({
  name,
  mimeType: "application/octet-stream",
  buffer: typeof content === "string" ? Buffer.from(content) : content,
});

async function openOnImport(page: Page, planner: PlannerFile): Promise<void> {
  await page.goto("./import");
  await expectEngineReady(page);
  const chooser = page.waitForEvent("filechooser");
  await page.getByRole("button", { name: "Open file…" }).click();
  await (await chooser).setFiles(planner);
}

const SAVED_BUILDS = `new Promise((resolve, reject) => {
  const request = indexedDB.open("theory-craft");
  request.onerror = () => reject(request.error);
  request.onsuccess = () => {
    const all = request.result.transaction("builds").objectStore("builds").getAll();
    all.onsuccess = () => {
      request.result.close();
      resolve(all.result);
    };
  };
})`;

const SavedPlannerSchema = z.array(
  z.object({ name: z.string(), from: z.literal("planner"), input: z.object({ text: z.string() }) }),
);

const reviewHeading = (page: Page) =>
  page.getByRole("heading", { level: 1, name: "Check the import" });

async function snapshot(page: Page, name: string): Promise<void> {
  if (VISUAL) await expect(page).toHaveScreenshot(`${name}.png`);
}

test.describe("planner file import", () => {
  test("a planner file opened on Import reaches the review with the engine's counts", async ({
    page,
  }) => {
    await openOnImport(page, file(DUELIST_FILE, DUELIST));

    await expect(reviewHeading(page)).toBeFocused();
    await expect(page.getByText(`From “${DUELIST_FILE}”`)).toBeVisible();
    const review = reviewPlanner(DUELIST_IMPORT, []);
    const identity = page.getByRole("region", { name: 'Round <Trip> & "Plan"' });
    await expect(identity).toContainText(review.verdictText);
    const needsLook = page.getByRole("region", { name: "Needs a look" });
    const cameIn = page.getByRole("region", { name: "What came in" });
    for (const row of review.needsLook) await expect(needsLook).toContainText(row.text);
    for (const row of review.cameIn) await expect(cameIn).toContainText(row.text);
    await expectAxeClean(page);
    await needsLook.getByRole("button", { name: /connected to the class start/ }).click();
    await snapshot(page, "planner-review-warnings");
  });

  test("Open build at level 1 creates the named build and opens it", async ({ page }) => {
    await openOnImport(page, file(DUELIST_FILE, DUELIST));
    await expect(reviewHeading(page)).toBeVisible();

    await page.getByRole("button", { name: "Open build" }).click();

    const name = 'Round <Trip> & "Plan"';
    await expect(page.getByRole("heading", { level: 1, name })).toBeVisible();
    await expect(page.getByRole("region", { name: "Notifications" })).toContainText(
      `Imported ${name}`,
    );
    const [saved, ...others] = SavedPlannerSchema.parse(await page.evaluate(SAVED_BUILDS));
    expect(others).toEqual([]);
    expect(saved?.name).toBe(name);
    const xml = saved?.input.text ?? "";
    expect(xml).toContain('<Build level="1" className="Duelist" ascendClassName="Master at Arms"');
    expect(xml).toContain(`ascendancyInternalId="${DUELIST_IMPORT.ascendancy ?? ""}"`);
    expect(xml).toContain(`nodes="${DUELIST_IMPORT.nodes.join(",")}"`);
    expect(xml).toBe(DUELIST_XML);
  });

  test("an empty planner object reaches the review with nothing recognised", async ({ page }) => {
    await openOnImport(page, file("empty.build", "{}"));

    await expect(page.getByText("Nothing in this file was recognised.")).toBeVisible();
    await expectAxeClean(page);
    await snapshot(page, "planner-review-nothing");
  });

  test("a truncated planner file shows the not-JSON error on Import", async ({ page }) => {
    await openOnImport(page, file("truncated.build", DUELIST.subarray(0, 40)));

    await expect(page.getByRole("main").getByRole("alert")).toContainText(
      "This file isn't valid JSON, so it can't be read as a planner file.",
    );
    await snapshot(page, "planner-import-error-json");
  });

  test("the review fits a narrow screen", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await openOnImport(page, file(DUELIST_FILE, DUELIST));

    await expect(reviewHeading(page)).toBeVisible();
    await expect(page.getByRole("button", { name: "Open build" })).toBeVisible();
    await expectAxeClean(page);
    await snapshot(page, "planner-review-narrow");
  });

  test("a planner file dropped on Start lands on the review", async ({ page }) => {
    await page.goto("./");
    await expectEngineReady(page);
    const text = DUELIST.toString("utf8");
    const transfer = await page.evaluateHandle(`(() => {
      const data = new DataTransfer();
      data.items.add(new File([${JSON.stringify(text)}], "dropped.build"));
      return data;
    })()`);

    await page.dispatchEvent("body", "dragenter", { dataTransfer: transfer });
    await expect(page.getByText("Drop a .build, .json, .xml or .txt file")).toBeVisible();
    await snapshot(page, "start-drop-overlay");
    await page.dispatchEvent("body", "drop", { dataTransfer: transfer });

    await expect(reviewHeading(page)).toBeVisible();
    await expect(page.getByText("From “dropped.build”")).toBeVisible();
  });

  test("the palette's Import planner file command opens the picker", async ({ page }) => {
    await page.goto("./");
    await expectEngineReady(page);
    await page.keyboard.press("Control+k");
    await page.getByRole("combobox", { name: "Search" }).fill("planner");
    await expect(page.getByRole("option", { name: /^Import planner file/ })).toBeVisible();
    const chooser = page.waitForEvent("filechooser");

    await page.keyboard.press("Enter");

    await (await chooser).setFiles(file(DUELIST_FILE, DUELIST));
    await expect(reviewHeading(page)).toBeVisible();
  });
});
