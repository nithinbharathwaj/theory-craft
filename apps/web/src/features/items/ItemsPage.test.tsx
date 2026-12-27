import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { MemoryRouter, Route, Routes } from "react-router";
import { beforeEach, describe, expect, it } from "vitest";

import type { EngineClient } from "../../engine/Engine.ts";
import { EngineError } from "../../engine/EngineError.ts";
import type { BuildText, CalcResult, ItemRead, ParsedItem } from "../../engine/contract.ts";
import { mechanicMessage } from "../../engine/mechanics.ts";
import { applyItemEdit, readItems } from "../../lib/build/items.ts";
import { BuildStoreProvider, type LoadedBuild, createBuildStore } from "../../stores/build.tsx";
import { CALC_RESULT, fakeEngine } from "../../test/fakeEngine.ts";
import { toastStore } from "../../ui/toast/toastStore.ts";
import { ItemsPage } from "./ItemsPage.tsx";
import { NOT_AN_ITEM } from "./PasteDialog.tsx";

const RING_TEXT = "Rarity: RARE\nDoom Spiral\nRuby Ring";
const HELM_TEXT = "Rarity: MAGIC\nIron Hat of the Whale";
const ODD_TEXT = "Rarity: RARE\nOdd";
const BAND_TEXT = "Rarity: MAGIC\nRuby Ring of the Whale";

function parsed(
  rarity: ParsedItem["rarity"],
  name: string,
  title: string | null,
  type: "Ring" | "Helmet" | "Two Hand Sword",
): ParsedItem {
  const tags = type === "Two Hand Sword" ? ["twohand", "sword"] : [type.toLowerCase()];
  return {
    kind: "Item",
    rarity,
    name,
    title,
    baseName: "Ruby Ring",
    base: { type, subType: null, tags },
    quality: null,
    itemLevel: null,
    corrupted: false,
    doubleCorrupted: false,
    mirrored: false,
    sanctified: false,
    lines: [{ section: "Explicit", text: "+20 to maximum Life", flags: [], supported: true }],
  };
}

const READS: ReadonlyMap<string, ItemRead> = new Map([
  [RING_TEXT, parsed("RARE", "Doom Spiral, Ruby Ring", "Doom Spiral", "Ring")],
  [HELM_TEXT, parsed("MAGIC", "Iron Hat of the Whale", null, "Helmet")],
  [BAND_TEXT, parsed("MAGIC", "Ruby Ring of the Whale", null, "Ring")],
]);

const XML =
  `<PathOfBuilding2><Build level="1"/><Items activeItemSet="1">` +
  `<Item id="1">${RING_TEXT}</Item><Item id="2">${HELM_TEXT}</Item><Item id="3">${ODD_TEXT}</Item>` +
  `<Item id="4">${BAND_TEXT}</Item>` +
  `<ItemSet id="1" title="Main"><Slot name="Ring 1" itemId="1"/></ItemSet>` +
  `<ItemSet id="2" title="Swap"><Slot name="Helmet" itemId="2"/></ItemSet>` +
  `</Items></PathOfBuilding2>`;

const RESULT: CalcResult = {
  ...CALC_RESULT,
  diagnostics: [
    { code: "unsupported-mechanic", severity: "warning", message: mechanicMessage("items") },
  ],
};

function loaded(input: BuildText): LoadedBuild {
  return { id: "b1", origin: "import", input, result: RESULT, createdAt: 0 };
}

function renderItems(input: BuildText = { format: "xml", text: XML }, engine?: EngineClient) {
  const calculated: BuildText[] = [];
  const store = createBuildStore({
    newId: () => "b1",
    engine:
      engine ??
      fakeEngine({
        calculate: (build) => {
          calculated.push(build);
          return Promise.resolve(RESULT);
        },
        readItems: (texts) =>
          Promise.resolve(
            texts.map((text) => READS.get(text) ?? { kind: "Unreadable", reason: "NoBase" }),
          ),
      }),
  });
  store.setState({ build: loaded(input) });
  render(
    <BuildStoreProvider store={store}>
      <MemoryRouter initialEntries={["/b/b1/items"]}>
        <Routes>
          <Route path="/b/:buildId/items" element={<ItemsPage />} />
        </Routes>
      </MemoryRouter>
    </BuildStoreProvider>,
  );
  return { store, calculated };
}

function lastItems(calculated: readonly BuildText[]) {
  return expect.poll(() => {
    const last = calculated.at(-1);
    return last === undefined ? undefined : readItems(last.text);
  });
}

function nextTabStop(): Element | undefined {
  const stops = [
    ...document.querySelectorAll<HTMLElement>(
      "a[href], button, select, textarea, input, [tabindex]",
    ),
  ].filter((element) => element.tabIndex >= 0 && element.getAttribute("aria-disabled") !== "true");
  const from = document.activeElement ?? document.body;
  return stops.find(
    (element) => (from.compareDocumentPosition(element) & Node.DOCUMENT_POSITION_FOLLOWING) !== 0,
  );
}

function grid() {
  return screen.getByRole("grid", { name: "Equipped items" });
}

function slot(name: string | RegExp) {
  return within(grid()).getByRole("button", { name });
}

beforeEach(() => {
  const toasts = toastStore().getState();
  for (const item of toasts.items) toasts.dismiss(item.id);
});

describe("ItemsPage", () => {
  it("shows the equipped slots by rarity, every item, and that gear is not calculated", async () => {
    renderItems();

    expect(screen.getByRole("heading", { level: 1, name: "Items" })).toHaveFocus();
    expect(document.title).toBe("Items · theory-craft");
    expect(screen.getByRole("complementary", { name: "Build stats" })).toBeInTheDocument();
    expect(
      await within(grid()).findByRole("button", { name: "Ring 1, Doom Spiral, Rare" }),
    ).toBeVisible();
    expect(slot("Helmet, empty")).toBeVisible();
    expect(within(grid()).getAllByRole("button")).toHaveLength(17);
    expect(screen.getByRole("heading", { level: 2, name: "All items (4)" })).toBeVisible();
    expect(await screen.findByRole("button", { name: /^Unreadable item/ })).toBeVisible();
    expect(screen.getByText(mechanicMessage("items"))).toBeVisible();
    expect(screen.getByRole("combobox", { name: "Item set" })).toHaveDisplayValue("Main");
    expect(screen.getByRole("button", { name: "Create item" })).toHaveAttribute(
      "aria-disabled",
      "true",
    );
  });

  it("selecting a slot shows its item and focuses the detail heading", async () => {
    renderItems();

    fireEvent.click(await within(grid()).findByRole("button", { name: /^Ring 1, Doom Spiral/ }));

    const heading = await screen.findByRole("heading", { level: 2, name: "Doom Spiral" });
    await expect.poll(() => document.activeElement).toBe(heading);
    expect(slot(/^Ring 1/).parentElement).toHaveAttribute("aria-selected", "true");
    expect(screen.getByText("+20 to maximum Life")).toBeVisible();
  });

  it("selecting an empty slot says so", async () => {
    renderItems();

    fireEvent.click(slot("Helmet, empty"));

    expect(await screen.findByRole("heading", { level: 2, name: "Helmet" })).toBeVisible();
    expect(screen.getByText("Slot is empty")).toBeVisible();
  });

  it("removing an equipped item recalculates without it and undo puts it back", async () => {
    const { calculated } = renderItems();
    fireEvent.click(await within(grid()).findByRole("button", { name: /^Ring 1, Doom Spiral/ }));

    fireEvent.click(await screen.findByRole("button", { name: "Remove" }));

    await lastItems(calculated).toMatchObject({ equipped: new Map() });
    await expect
      .poll(() => toastStore().getState().items.at(-1)?.title)
      .toBe("Removed Doom Spiral");
    toastStore().getState().items.at(-1)?.action?.onAction();
    await lastItems(calculated).toMatchObject({ equipped: new Map([["Ring 1", 1]]) });
  });

  it("equips an unequipped item in the slot chosen last, naming what it replaces", async () => {
    const { calculated } = renderItems();
    fireEvent.click(await within(grid()).findByRole("button", { name: /^Ring 1, Doom Spiral/ }));

    fireEvent.click(await screen.findByRole("button", { name: /^Ruby Ring of the Whale/ }));

    const target = await screen.findByRole("combobox", { name: "Equip in" });
    expect(target).toHaveDisplayValue("Ring 1");
    expect(screen.getByText("Replaces Doom Spiral")).toBeVisible();
    expect(
      within(target)
        .getAllByRole("option")
        .map((option) => option.textContent),
    ).toEqual(["Ring 1", "Ring 2"]);
    fireEvent.change(target, { target: { value: "Ring 2" } });
    expect(screen.getByText("Slot is empty")).toBeVisible();
    fireEvent.click(screen.getByRole("button", { name: "Equip" }));
    await lastItems(calculated).toMatchObject({
      equipped: new Map([
        ["Ring 1", 1],
        ["Ring 2", 4],
      ]),
    });
  });

  it("offers only the slots an item fits, ignoring a last slot it doesn't", async () => {
    renderItems();
    fireEvent.click(slot("Weapon, empty"));

    fireEvent.click(await screen.findByRole("button", { name: /^Iron Hat of the Whale/ }));

    const target = await screen.findByRole("combobox", { name: "Equip in" });
    expect(target).toHaveDisplayValue("Helmet");
    expect(within(target).getAllByRole("option")).toHaveLength(1);
  });

  it("shows an item in a slot it can't go in as an empty slot with a note", async () => {
    renderItems({
      format: "xml",
      text: XML.replace('<Slot name="Ring 1" itemId="1"/>', '<Slot name="Weapon 1" itemId="2"/>'),
    });

    fireEvent.click(await within(grid()).findByRole("button", { name: "Weapon, empty" }));

    expect(await screen.findByText("Slot is empty")).toBeVisible();
    expect(
      await screen.findByText(
        "Iron Hat of the Whale can't go in this slot, so it is left out, as Path of Building does.",
      ),
    ).toBeVisible();
  });
  it("Delete on an equipped slot unequips it", async () => {
    const { calculated } = renderItems();
    const ring = await within(grid()).findByRole("button", { name: /^Ring 1, Doom Spiral/ });

    fireEvent.keyDown(ring, { key: "Delete" });

    await lastItems(calculated).toMatchObject({ equipped: new Map() });
  });

  it("focusing a list item previews it and E equips it in a free slot it fits", async () => {
    const { calculated } = renderItems();
    const hat = await screen.findByRole("button", { name: /^Iron Hat/ });

    fireEvent.focus(hat);
    expect(
      within(screen.getByRole("complementary", { name: "Item preview" })).getByRole("heading", {
        level: 2,
      }),
    ).toHaveTextContent("Iron Hat of the Whale");
    fireEvent.keyDown(hat, { key: "e" });

    await lastItems(calculated).toMatchObject({
      equipped: new Map([
        ["Ring 1", 1],
        ["Helmet", 2],
      ]),
    });
    fireEvent.keyDown(screen.getByRole("button", { name: /^Ruby Ring of the Whale/ }), {
      key: "e",
    });
    await lastItems(calculated).toMatchObject({
      equipped: new Map([
        ["Ring 1", 1],
        ["Helmet", 2],
        ["Ring 2", 4],
      ]),
    });
  });

  it("Enter on a list item selects it, ends the preview and focuses its heading", async () => {
    renderItems();
    const band = await screen.findByRole("button", { name: /^Ruby Ring of the Whale/ });
    act(() => {
      band.focus();
    });
    expect(screen.getByRole("complementary", { name: "Item preview" })).toBeVisible();

    fireEvent.keyDown(band, { key: "Enter" });

    const heading = await screen.findByRole("heading", {
      level: 2,
      name: "Ruby Ring of the Whale",
    });
    await expect.poll(() => document.activeElement).toBe(heading);
    expect(screen.queryByRole("complementary", { name: "Item preview" })).not.toBeInTheDocument();
    expect(nextTabStop()).toBe(screen.getByRole("combobox", { name: "Equip in" }));
  });

  it("undo of a removal restores the item in the set it was removed from", async () => {
    const { calculated } = renderItems();
    fireEvent.click(await within(grid()).findByRole("button", { name: /^Ring 1, Doom Spiral/ }));
    fireEvent.click(await screen.findByRole("button", { name: "Remove" }));
    await lastItems(calculated).toMatchObject({ equipped: new Map() });
    await expect
      .poll(() => toastStore().getState().items.at(-1)?.title)
      .toBe("Removed Doom Spiral");

    fireEvent.change(screen.getByRole("combobox", { name: "Item set" }), {
      target: { value: "2" },
    });
    await lastItems(calculated).toMatchObject({ activeSet: 2 });
    toastStore()
      .getState()
      .items.findLast((item) => item.title === "Removed Doom Spiral")
      ?.action?.onAction();

    await expect
      .poll(() => {
        const last = calculated.at(-1);
        return last === undefined
          ? undefined
          : readItems(applyItemEdit(last.text, { kind: "setActiveSet", id: 1 })).equipped;
      })
      .toEqual(new Map([["Ring 1", 1]]));
    expect(readItems(calculated.at(-1)?.text ?? "")).toMatchObject({
      activeSet: 2,
      equipped: new Map([["Helmet", 2]]),
    });
  });

  it("switching the item set recalculates with that set active", async () => {
    const { calculated } = renderItems();

    fireEvent.change(screen.getByRole("combobox", { name: "Item set" }), {
      target: { value: "2" },
    });

    await lastItems(calculated).toMatchObject({ activeSet: 2, equipped: new Map([["Helmet", 2]]) });
  });

  it("says a build with no items has none and offers to paste one", () => {
    renderItems({ format: "xml", text: "<PathOfBuilding2/>" });

    expect(screen.getByText("No items yet")).toBeVisible();
    expect(screen.getByText("Paste an item copied from the game or from trade.")).toBeVisible();
    fireEvent.click(screen.getAllByRole("button", { name: "Paste item" })[1] ?? document.body);
    expect(screen.getByRole("dialog", { name: "Paste item" })).toBeVisible();
  });

  it("pastes an item into the chosen slot and recalculates with it equipped", async () => {
    const { calculated } = renderItems();
    fireEvent.click(await within(grid()).findByRole("button", { name: /^Ring 1, Doom Spiral/ }));
    fireEvent.click(screen.getByRole("button", { name: "Paste item" }));
    const dialog = screen.getByRole("dialog", { name: "Paste item" });
    expect(within(dialog).getByRole("combobox", { name: "Equip in" })).toHaveDisplayValue("Ring 1");
    expect(within(dialog).getByText("Replaces Doom Spiral")).toBeVisible();

    fireEvent.change(within(dialog).getByRole("textbox", { name: "Item text" }), {
      target: { value: `  ${HELM_TEXT}\n\n` },
    });
    expect(
      await within(dialog).findByRole("heading", { level: 2, name: "Iron Hat of the Whale" }),
    ).toBeVisible();
    fireEvent.change(within(dialog).getByRole("combobox", { name: "Equip in" }), {
      target: { value: "Helmet" },
    });
    fireEvent.click(within(dialog).getByRole("button", { name: "Add item" }));

    await lastItems(calculated).toMatchObject({
      items: [{ id: 1 }, { id: 2 }, { id: 3 }, { id: 4 }, { id: 5, text: HELM_TEXT }],
      equipped: new Map([
        ["Ring 1", 1],
        ["Helmet", 5],
      ]),
    });
    await expect.poll(() => screen.queryByRole("dialog")).toBeNull();
  });

  it("adds a pasted item without equipping it when asked not to", async () => {
    const { calculated } = renderItems();
    fireEvent.click(screen.getByRole("button", { name: "Paste item" }));
    const dialog = screen.getByRole("dialog", { name: "Paste item" });
    fireEvent.change(within(dialog).getByRole("textbox", { name: "Item text" }), {
      target: { value: RING_TEXT },
    });

    expect(within(dialog).getByRole("combobox", { name: "Equip in" })).toHaveDisplayValue(
      "Don't equip",
    );
    expect(
      await within(dialog).findByRole("heading", { level: 2, name: "Doom Spiral" }),
    ).toBeVisible();
    fireEvent.click(within(dialog).getByRole("button", { name: "Add item" }));

    await lastItems(calculated).toMatchObject({ equipped: new Map([["Ring 1", 1]]) });
    expect(calculated.at(-1)?.text.match(/<Item /g)).toHaveLength(5);
  });

  it("opens the paste dialog with the clipboard text on Ctrl V outside a text field", async () => {
    renderItems();

    const event = new Event("paste", { bubbles: true, cancelable: true });
    Object.assign(event, { clipboardData: { getData: () => RING_TEXT } });
    document.body.dispatchEvent(event);

    const dialog = await screen.findByRole("dialog", { name: "Paste item" });
    expect(event.defaultPrevented).toBe(true);
    expect(within(dialog).getByRole("textbox", { name: "Item text" })).toHaveValue(RING_TEXT);
  });

  it("says pasted text that is not an item isn't one and cannot be added", async () => {
    renderItems();
    fireEvent.click(screen.getByRole("button", { name: "Paste item" }));
    const dialog = screen.getByRole("dialog", { name: "Paste item" });

    fireEvent.change(within(dialog).getByRole("textbox", { name: "Item text" }), {
      target: { value: "hello there" },
    });

    expect(await within(dialog).findByRole("alert")).toHaveTextContent(NOT_AN_ITEM);
    expect(within(dialog).getByRole("textbox", { name: "Item text" })).toHaveAttribute(
      "aria-invalid",
      "true",
    );
    expect(within(dialog).getByRole("button", { name: "Add item" })).toHaveAttribute(
      "aria-disabled",
      "true",
    );
    fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("asks before Esc discards pasted item text", () => {
    renderItems();
    fireEvent.click(screen.getByRole("button", { name: "Paste item" }));
    const dialog = screen.getByRole("dialog", { name: "Paste item" });
    fireEvent.change(within(dialog).getByRole("textbox", { name: "Item text" }), {
      target: { value: RING_TEXT },
    });

    fireEvent.keyDown(dialog, { key: "Escape" });

    expect(within(dialog).getByRole("alert")).toHaveTextContent(
      "Discard the item text you pasted?",
    );
    fireEvent.click(within(dialog).getByRole("button", { name: "Discard" }));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("says when the engine cannot read the items", async () => {
    renderItems(
      undefined,
      fakeEngine({
        readItems: () => Promise.reject(new EngineError({ source: "worker", kind: "timeout" })),
      }),
    );

    expect(await screen.findByText("The items couldn't be read by the engine.")).toBeVisible();
  });

  it("says when the build code is damaged", async () => {
    renderItems({ format: "code", text: "not base64!" });

    expect(
      await screen.findByText("This build's code is damaged, so its items can't be shown."),
    ).toBeVisible();
  });
});
