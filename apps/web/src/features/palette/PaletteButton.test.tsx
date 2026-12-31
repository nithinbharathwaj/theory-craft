import { fireEvent, render, screen, within } from "@testing-library/react";
import { MemoryRouter, Route, Routes, useLocation } from "react-router";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { EngineClient } from "../../engine/Engine.ts";
import { EngineError } from "../../engine/EngineError.ts";
import { BuildStoreProvider, createBuildStore } from "../../stores/build.tsx";
import { fakeEngine } from "../../test/fakeEngine.ts";
import { toastStore } from "../../ui/toast/toastStore.ts";
import { EXAMPLE_FAILED, PaletteButton } from "./PaletteButton.tsx";

const SAMPLES = [
  { id: "witch-l50", label: "Witch example", code: "eJxW", className: "Witch", level: 50 },
];

function Location() {
  const location = useLocation();
  return <p>At {location.pathname + location.search}</p>;
}

function renderPalette(
  engine: EngineClient = fakeEngine(),
  onOpenShortcuts: () => void = () => undefined,
) {
  const store = createBuildStore({ engine, newId: () => "b1" });
  return render(
    <BuildStoreProvider store={store}>
      <MemoryRouter>
        <PaletteButton onOpenShortcuts={onOpenShortcuts} />
        <Routes>
          <Route path="*" element={<Location />} />
        </Routes>
      </MemoryRouter>
    </BuildStoreProvider>,
  );
}

const searchButton = () => screen.getByRole("button", { name: "Search" });

function openWithShortcut() {
  fireEvent.keyDown(window, { key: "k", ctrlKey: true });
  return screen.getByRole("combobox", { name: "Search" });
}

const activeOption = (combobox: HTMLElement) =>
  document.getElementById(combobox.getAttribute("aria-activedescendant") ?? "");

describe("PaletteButton", () => {
  const scrolled = vi.fn<(options?: ScrollIntoViewOptions | boolean) => void>();

  beforeEach(() => {
    vi.spyOn(globalThis, "fetch").mockResolvedValue(Response.json(SAMPLES));
    scrolled.mockClear();
    Object.defineProperty(Element.prototype, "scrollIntoView", {
      configurable: true,
      value: scrolled,
    });
  });

  it("toggles the palette with Ctrl K and focuses its search field", () => {
    renderPalette();

    const combobox = openWithShortcut();
    expect(screen.getByRole("dialog", { name: "Command palette" })).toBeInTheDocument();
    expect(combobox).toHaveFocus();

    fireEvent.keyDown(combobox, { key: "k", ctrlKey: true });
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("opens the palette on / outside a text field", () => {
    renderPalette();

    fireEvent.keyDown(document.body, { key: "/" });

    expect(screen.getByRole("combobox", { name: "Search" })).toHaveFocus();
  });

  it("leaves / to a text field that has focus", () => {
    renderPalette();
    const field = document.createElement("textarea");
    document.body.append(field);

    fireEvent.keyDown(field, { key: "/" });

    expect(screen.queryByRole("dialog")).toBeNull();
    field.remove();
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
    [
      "the close button",
      () => fireEvent.click(screen.getByRole("button", { name: "Esc to close" })),
    ],
    [
      "a click on the scrim",
      (combobox: HTMLElement) => {
        const scrim = combobox.closest("[role=dialog]")?.previousElementSibling;
        if (scrim instanceof HTMLElement) fireEvent.click(scrim);
      },
    ],
  ])("closes on %s and returns focus to the Search button", (_, close) => {
    renderPalette();
    const trigger = searchButton();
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

  it("opens the keyboard shortcuts from the Keyboard shortcuts command", async () => {
    const onOpenShortcuts = vi.fn<() => void>();
    renderPalette(fakeEngine(), onOpenShortcuts);
    const combobox = openWithShortcut();
    fireEvent.change(combobox, { target: { value: "keyboard" } });
    await screen.findByRole("option", { name: /^Keyboard shortcuts/ });

    fireEvent.keyDown(combobox, { key: "Enter" });

    expect(screen.queryByRole("dialog")).toBeNull();
    expect(onOpenShortcuts).toHaveBeenCalledOnce();
  });

  it("scrolls the active option into view", async () => {
    renderPalette();
    const combobox = openWithShortcut();
    await screen.findByRole("option", { name: /^New Witch build/ });
    scrolled.mockClear();

    fireEvent.keyDown(combobox, { key: "ArrowUp" });

    expect(scrolled).toHaveBeenCalledWith({ block: "nearest" });
    expect(scrolled.mock.contexts.at(-1)).toBe(activeOption(combobox));
  });

  it("handles keys pressed anywhere in the dialog", () => {
    renderPalette();
    openWithShortcut();
    const dialog = screen.getByRole("dialog");

    fireEvent.keyDown(within(dialog).getByText(/to move/), { key: "Escape" });

    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("keeps focus in the search field when the rest of the dialog is pressed", () => {
    renderPalette();
    const combobox = openWithShortcut();
    const footer = within(screen.getByRole("dialog")).getByText(/to move/);

    expect(fireEvent.mouseDown(footer)).toBe(false);
    expect(fireEvent.mouseDown(combobox)).toBe(true);
  });

  it("makes the page behind it inert until it closes or unmounts", () => {
    const { container, unmount } = renderPalette();
    const combobox = openWithShortcut();

    expect(container).toHaveAttribute("inert");
    fireEvent.keyDown(combobox, { key: "Escape" });
    expect(container).not.toHaveAttribute("inert");

    openWithShortcut();
    unmount();
    expect(container).not.toHaveAttribute("inert");
  });

  it("imports a picked example and opens the build", async () => {
    const calculate = vi.fn<EngineClient["calculate"]>().mockResolvedValue({
      output: { Life: 1 },
      diagnostics: [],
      timings: { totalMs: 1 },
    });
    renderPalette(fakeEngine({ calculate }));
    const combobox = openWithShortcut();
    fireEvent.change(combobox, { target: { value: "open example" } });
    await screen.findByRole("option", { name: /^Open example: Witch/ });

    fireEvent.keyDown(combobox, { key: "Enter" });

    expect(await screen.findByText("At /b/b1")).toBeInTheDocument();
    expect(calculate).toHaveBeenCalledWith({ format: "code", text: "eJxW" });
  });

  it.each([
    [
      "the engine rejects it",
      new EngineError({ source: "build", error: { kind: "Corrupt" } }),
      "This doesn't look like a Path of Building code. Check that you copied the whole code.",
    ],
    ["something else fails", new TypeError("bug"), EXAMPLE_FAILED],
  ])("reports an example that fails because %s in a toast", async (_, error, body) => {
    renderPalette(fakeEngine({ calculate: () => Promise.reject(error) }));
    const combobox = openWithShortcut();
    fireEvent.change(combobox, { target: { value: "open example" } });
    await screen.findByRole("option", { name: /^Open example: Witch/ });
    const before = toastStore().getState().items.length;

    fireEvent.keyDown(combobox, { key: "Enter" });

    await vi.waitFor(() => {
      expect(toastStore().getState().items.length).toBe(before + 1);
    });
    expect(toastStore().getState().items.at(-1)).toMatchObject({
      tone: "error",
      title: "Couldn't open the example",
      body,
    });
    expect(screen.getByText("At /")).toBeInTheDocument();
  });

  it("opens the file picker from Import planner file and takes the chosen file to Import", async () => {
    renderPalette();
    const picker = document.querySelector<HTMLInputElement>("input[type=file]");
    if (picker === null) throw new Error("no file input");
    const opened = vi.spyOn(picker, "click").mockImplementation(() => undefined);
    const combobox = openWithShortcut();
    fireEvent.change(combobox, { target: { value: "planner" } });
    await screen.findByRole("option", { name: /^Import planner file/ });

    fireEvent.keyDown(combobox, { key: "Enter" });

    expect(opened).toHaveBeenCalledOnce();
    expect(screen.queryByRole("dialog")).toBeNull();
    fireEvent.change(picker, { target: { files: [new File(["{}"], "plan.build")] } });
    expect(screen.getByText("At /import")).toBeInTheDocument();
  });
});
