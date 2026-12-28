import { readFileSync } from "node:fs";

import { type Page, expect, test } from "@playwright/test";

import { TreeOpsSchema } from "../src/engine/contract.ts";
import { expectAxeClean } from "./axe.ts";
import { hoverNode, openImportedTree } from "./treeHook.ts";

const NO_WEBGL2 = `(() => {
  const getContext = HTMLCanvasElement.prototype.getContext;
  HTMLCanvasElement.prototype.getContext = function (type, ...rest) {
    return type === "webgl2" ? null : getContext.call(this, type, ...rest);
  };
})()`;

async function openWitchTree(page: Page): Promise<void> {
  await page.goto("./new/details?class=witch&ascendancy=later&level=1");
  await expect(page.getByRole("textbox", { name: "Build name" })).toHaveValue("Witch build");
  await page.getByRole("button", { name: "Create build" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Witch build" })).toBeFocused();

  await page.getByRole("link", { name: /Passive tree/ }).click();

  await expect(page).toHaveURL(/\/b\/[^/]+\/tree$/);
  await expect(page).toHaveTitle("Passive tree · theory-craft");
}

test.describe("passive tree", () => {
  test("a new build opens its tree from the overview and passes axe", async ({ page }) => {
    await openWitchTree(page);

    const tree = page.getByRole("application", { name: "Passive tree" });
    await expect(tree.locator("canvas")).toBeVisible();
    await expectAxeClean(page);
  });

  test("without WebGL 2 the allocated passives are listed and pass axe", async ({ page }) => {
    await page.addInitScript(NO_WEBGL2);
    await openWitchTree(page);

    await expect(
      page.getByText("This browser can't draw the passive tree because WebGL 2 is unavailable."),
    ).toBeVisible();
    await expect(page.getByRole("application", { name: "Passive tree" })).toHaveCount(0);
    const list = page.getByRole("region", { name: "Allocated passives" });
    await expect(
      list.getByRole("region", { name: "Class start" }).getByRole("listitem"),
    ).toHaveCount(1);
    await expectAxeClean(page);
  });
});

const SAMPLE_OPS = TreeOpsSchema.parse(
  JSON.parse(
    readFileSync(
      new URL("../../../crates/wasm/tests/samples/pathing/ops.json", import.meta.url),
      "utf8",
    ),
  ),
).ops;

test.describe("passive tree editing", () => {
  test("allocating and removing a path follows the committed pathing sample", async ({ page }) => {
    const canvas = await openImportedTree(page, "tree-life-witch-l90");
    const path = SAMPLE_OPS.map((op) => op.node_id);
    const [root] = path;
    const target = path.at(-1);
    if (root === undefined || target === undefined) throw new Error("the sample has no path");

    const before = await hoverNode(page, canvas, target);
    await expect(before.tooltip).toContainText(`Takes ${String(path.length)} points`);
    await expect(before.tooltip).toContainText("Click to allocate");
    await expectAxeClean(page);

    await before.click();
    await expect(before.tooltip).toContainText("Allocated");
    await expect(before.tooltip).toContainText("Frees 1 point");
    for (const node of path) {
      const { tooltip } = await hoverNode(page, canvas, node);
      await expect(tooltip, `node ${String(node)}`).toContainText("Allocated");
    }

    const removal = await hoverNode(page, canvas, root);
    await expect(removal.tooltip).toContainText(`Frees ${String(path.length)} points`);
    await removal.click();
    await expect(removal.tooltip).toContainText("Click to allocate");
    const after = await hoverNode(page, canvas, target);
    await expect(after.tooltip).toContainText(`Takes ${String(path.length)} points`);
  });

  test("hovering an allocated passive previews its removal's stat changes in the tooltip and the sidebar", async ({
    page,
  }) => {
    const canvas = await openImportedTree(page, "tree-life-witch-l90");

    const hovered = await hoverNode(page, canvas, 57110);

    const chip = { name: /^Total Life decreases by 21, [\d.]+ percent, worse$/ };
    await expect(hovered.tooltip.getByRole("img", chip)).toBeVisible();
    const sidebar = page.getByRole("complementary", { name: "Build stats" });
    await expect(sidebar.getByRole("img", chip)).toBeVisible();
    await expectAxeClean(page);
    await page.mouse.move(1, 1);
    await expect(sidebar.getByRole("img", chip)).toHaveCount(0);
  });

  test("a weapon-set build shows its set and explains why a path from it is refused", async ({
    page,
  }) => {
    const canvas = await openImportedTree(page, "tree-weapon-set-orphan-witch-l50");

    const weaponSet = await hoverNode(page, canvas, 44871);
    await expect(weaponSet.tooltip).toContainText("Allocated in weapon set 1");

    const refused = await hoverNode(page, canvas, 56216);
    await expect(refused.tooltip).toContainText("Takes 1 point");
    await refused.click();
    const alert = page.getByRole("alert").filter({ hasText: "Couldn't allocate" });
    await expect(alert).toContainText(
      "The path to this passive starts in a weapon set. Allocating through weapon sets isn't supported yet.",
    );
    await expectAxeClean(page);
  });

  test("search counts the matching passives, says when none match and Esc clears it", async ({
    page,
  }) => {
    await openImportedTree(page, "tree-life-witch-l90");
    const search = page.getByRole("searchbox", { name: "Search nodes" });
    const count = page.getByRole("search").getByRole("status");

    await search.fill("maximum life");
    await expect(count).toHaveText(/^\d+ matches$/);
    await expectAxeClean(page);

    await search.fill("no such passive");
    await expect(count).toHaveText("No matches");
    await search.press("Escape");
    await expect(search).toHaveValue("");
  });

  test("the ascendancy select changes a new build's ascendancy and keeps it", async ({ page }) => {
    await openWitchTree(page);
    const select = page.getByRole("combobox", { name: "Ascendancy" });
    await expect(select).toHaveText("No ascendancy");

    await select.focus();
    await select.press("ArrowDown");
    await expect(page.getByRole("listbox", { name: "Ascendancy" })).toBeVisible();
    await expectAxeClean(page);
    await select.press("ArrowDown");
    await select.press("Enter");

    await expect(select).not.toHaveAttribute("aria-disabled");
    await expect(select).toHaveText("Infernalist");
    await expect(select).toBeFocused();
    await expectAxeClean(page);
    await page.goBack();
    await expect(page.getByRole("list", { name: "Character" })).toContainText("Infernalist");
  });

  test("switching Lessons in War's inferred variant drops the old variant's passives", async ({
    page,
  }) => {
    const canvas = await openImportedTree(page, "tree-variant-inferred-duelist-l50");
    for (const node of [9029, 5252]) {
      await expect((await hoverNode(page, canvas, node)).tooltip).toContainText("Allocated");
    }

    await (await hoverNode(page, canvas, 635)).rightClick();
    const picker = page.getByRole("dialog", { name: "Lessons in War" });
    await expect(picker.getByRole("radio", { checked: true })).toHaveCount(1);
    await expect(picker.getByRole("radio", { name: /Redblade/ })).not.toBeChecked();
    await expectAxeClean(page);
    await picker.getByRole("radio", { name: /Redblade/ }).check();
    await picker.getByRole("button", { name: "Choose" }).click();
    await expect(picker).toBeHidden();

    for (const node of [9029, 5252]) {
      await expect((await hoverNode(page, canvas, node)).tooltip).not.toContainText("Allocated");
    }
    await (await hoverNode(page, canvas, 635)).rightClick();
    await expect(picker.getByRole("radio", { name: /Redblade/ })).toBeChecked();
  });
});
