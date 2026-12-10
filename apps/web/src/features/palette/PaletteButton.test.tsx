import { fireEvent, render, screen, within } from "@testing-library/react";
import { MemoryRouter, Route, Routes, useLocation } from "react-router";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { BuildStoreProvider, createBuildStore } from "../../stores/build.tsx";
import { fakeEngine } from "../../test/fakeEngine.ts";
import { PaletteButton } from "./PaletteButton.tsx";

const SAMPLES = [
  { id: "witch-l50", label: "Witch example", code: "eJxW", className: "Witch", level: 50 },
];

function Location() {
  const location = useLocation();
  return <p>At {location.pathname + location.search}</p>;
}

function renderPalette() {
  const store = createBuildStore({ engine: fakeEngine() });
  render(
    <BuildStoreProvider store={store}>
      <MemoryRouter>
        <PaletteButton />
        <Routes>
          <Route path="*" element={<Location />} />
        </Routes>
      </MemoryRouter>
    </BuildStoreProvider>,
  );
  return screen.getByRole("button", { name: "Search" });
}

function openWithShortcut() {
  fireEvent.keyDown(window, { key: "k", ctrlKey: true });
  return screen.getByRole("combobox", { name: "Search" });
}

const activeOption = (combobox: HTMLElement) =>
  document.getElementById(combobox.getAttribute("aria-activedescendant") ?? "");

describe("PaletteButton", () => {
  beforeEach(() => {
    vi.spyOn(globalThis, "fetch").mockResolvedValue(Response.json(SAMPLES));
  });

  it("toggles the palette with Ctrl K and focuses its search field", () => {
    renderPalette();

    const combobox = openWithShortcut();
    expect(screen.getByRole("dialog", { name: "Command palette" })).toBeInTheDocument();
    expect(combobox).toHaveFocus();

    fireEvent.keyDown(combobox, { key: "k", ctrlKey: true });
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("moves the active option with the arrow keys, wrapping at the ends", async () => {
    renderPalette();
    const combobox = openWithShortcut();
    await screen.findByRole("option", { name: /^New Witch build/ });

    expect(activeOption(combobox)).toHaveTextContent("New build");
    fireEvent.keyDown(combobox, { key: "ArrowDown" });
    expect(activeOption(combobox)).toHaveTextContent("Import build");
    fireEvent.keyDown(combobox, { key: "ArrowUp" });
    fireEvent.keyDown(combobox, { key: "ArrowUp" });
    expect(activeOption(combobox)).toHaveTextContent(/^New Witch build/);
    expect(activeOption(combobox)).toHaveAttribute("aria-selected", "true");
  });

  it.each([
    ["Escape", (combobox: HTMLElement) => fireEvent.keyDown(combobox, { key: "Escape" })],
    ["the close button", () => fireEvent.click(screen.getByRole("button", { name: "Close" }))],
    [
      "a click on the scrim",
      (combobox: HTMLElement) => {
        const scrim = combobox.closest("[role=dialog]")?.previousElementSibling;
        if (scrim instanceof HTMLElement) fireEvent.click(scrim);
      },
    ],
  ])("closes on %s and returns focus to the Search button", (_, close) => {
    const trigger = renderPalette();
    trigger.focus();
    fireEvent.click(trigger);

    close(screen.getByRole("combobox", { name: "Search" }));

    expect(screen.queryByRole("dialog")).toBeNull();
    expect(trigger).toHaveFocus();
  });

  it("says so when nothing matches", () => {
    renderPalette();
    const combobox = openWithShortcut();

    fireEvent.change(combobox, { target: { value: "zzz" } });

    expect(within(screen.getByRole("dialog")).getByRole("status")).toHaveTextContent(
      "No matches for “zzz”. Try a class, an example or a command.",
    );
    expect(combobox).toHaveAttribute("aria-expanded", "false");
    expect(combobox).not.toHaveAttribute("aria-activedescendant");
  });

  it("runs the active class with Enter and opens its ascendancy step", async () => {
    renderPalette();
    const combobox = openWithShortcut();
    fireEvent.change(combobox, { target: { value: "witch build" } });
    await screen.findByRole("option", { name: /^New Witch build/ });

    fireEvent.keyDown(combobox, { key: "Enter" });

    expect(screen.queryByRole("dialog")).toBeNull();
    expect(await screen.findByText("At /new/ascendancy?class=witch")).toBeInTheDocument();
  });
});
