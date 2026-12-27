import { type Page, expect, test } from "@playwright/test";

import { readGolden } from "../scripts/fixtures.ts";
import { expectAxeClean } from "./axe.ts";
import { expectEngineReady, importCode } from "./importBuild.ts";

const FIXTURE = {
  id: "gear-jewellery-mods-mercenary-l50",
  golden: "gear-jewellery-mods-mercenary-l50",
};

const BOOTS = [
  "Item Class: Boots",
  "Rarity: Rare",
  "Gale Stride",
  "Rawhide Boots",
  "--------",
  "Item Level: 60",
  "--------",
  "+20 to maximum Life",
  "This line is not a modifier",
].join("\n");

async function openItems(page: Page): Promise<void> {
  await importCode(page, readGolden(FIXTURE).code);
  await page
    .getByRole("navigation", { name: "Build sections" })
    .getByRole("link", { name: "Items" })
    .click();
  await expect(page.getByRole("heading", { level: 1, name: "Items" })).toBeFocused();
}

function slot(page: Page, name: string | RegExp) {
  return page.getByRole("grid", { name: "Equipped items" }).getByRole("button", { name });
}

test.describe("items screen", () => {
  test("shows the imported items in their slots and the selected one, and passes axe", async ({
    page,
  }) => {
    await openItems(page);

    await expect(slot(page, "Ring 1, Blood Loop, Rare")).toBeVisible();
    await expect(slot(page, "Belt, Grip Clasp, Rare")).toBeVisible();
    await expect(slot(page, "Helmet, empty")).toBeVisible();
    await expect(page.getByRole("heading", { level: 2, name: "All items (4)" })).toBeVisible();

    await slot(page, /^Amulet, Soul Torc/).click();
    await expect(page.getByRole("heading", { level: 2, name: "Soul Torc" })).toBeFocused();
    await expect(page.getByText("+30 to Spirit")).toBeVisible();
    await expectAxeClean(page);
  });

  test("a pasted item is equipped, recalculated and saved", async ({ page }) => {
    await openItems(page);
    await slot(page, "Boots, empty").click();

    await page.getByRole("button", { name: "Paste item" }).click();
    const dialog = page.getByRole("dialog", { name: "Paste item" });
    await dialog.getByRole("textbox", { name: "Item text" }).fill(BOOTS);
    await expect(dialog.getByRole("heading", { level: 2, name: "Gale Stride" })).toBeVisible();
    await expect(dialog.getByText("Not supported")).toBeVisible();
    await expect(dialog.getByRole("combobox", { name: "Equip in" })).toHaveValue("Boots");
    await expectAxeClean(page);
    await dialog.getByRole("button", { name: "Add item" }).click();

    await expect(dialog).toBeHidden();
    await expect(slot(page, "Boots, Gale Stride, Rare")).toBeVisible();
    await expectEngineReady(page);
    await page.reload();
    await expect(slot(page, "Boots, Gale Stride, Rare")).toBeVisible();
  });

  test("text that is not an item is refused, and Esc asks before discarding it", async ({
    page,
  }) => {
    await openItems(page);
    await page.getByRole("button", { name: "Paste item" }).click();
    const dialog = page.getByRole("dialog", { name: "Paste item" });

    await dialog.getByRole("textbox", { name: "Item text" }).fill("hello there");

    await expect(dialog.getByRole("alert")).toHaveText(
      "That doesn't look like an item. Copy it in game with Ctrl C while hovering the item.",
    );
    await expect(dialog.getByRole("button", { name: "Add item" })).toHaveAttribute(
      "aria-disabled",
      "true",
    );

    await page.keyboard.press("Escape");
    await expect(dialog.getByText("Discard the item text you pasted?")).toBeVisible();
    await expect(dialog.getByRole("button", { name: "Keep editing" })).toBeFocused();
    await dialog.getByRole("button", { name: "Discard" }).click();
    await expect(dialog).toBeHidden();
  });
});
