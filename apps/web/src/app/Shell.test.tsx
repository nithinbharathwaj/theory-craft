import { fireEvent, render, screen, within } from "@testing-library/react";
import { MemoryRouter, Route, Routes, useLocation } from "react-router";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { type LoadedBuild, BuildStoreProvider, createBuildStore } from "../stores/build.tsx";
import { createPreferencesStore } from "../stores/preferences.ts";
import { PreferencesStoreProvider } from "../stores/preferencesContext.tsx";
import { CALC_RESULT, fakeEngine } from "../test/fakeEngine.ts";
import { Shell } from "./Shell.tsx";

const BUILD: LoadedBuild = {
  id: "b1",
  origin: "import",
  input: { format: "code", text: "eJw" },
  result: CALC_RESULT,
  createdAt: 0,
};

function Location() {
  return <p>At {useLocation().pathname}</p>;
}

function renderShell(path: string) {
  const store = createBuildStore({ engine: fakeEngine() });
  store.setState({ build: BUILD });
  const items = new Map<string, string>();
  const preferences = createPreferencesStore({
    storage: () => ({
      getItem: (key) => items.get(key) ?? null,
      setItem: (key, value) => items.set(key, value),
    }),
    matchMedia: () => ({
      matches: false,
      addEventListener: () => undefined,
      removeEventListener: () => undefined,
    }),
    root: document.createElement("div"),
  });
  render(
    <BuildStoreProvider store={store}>
      <PreferencesStoreProvider store={preferences.store}>
        <MemoryRouter initialEntries={[path]}>
          <Shell>
            <Routes>
              <Route path="*" element={<Location />} />
            </Routes>
          </Shell>
        </MemoryRouter>
      </PreferencesStoreProvider>
    </BuildStoreProvider>,
  );
}

const location = () => screen.getByText(/^At /);
const key = (k: string, target: Element = document.body) => {
  fireEvent.keyDown(target, { key: k });
};

describe("Shell", () => {
  beforeEach(() => {
    vi.spyOn(globalThis, "fetch").mockResolvedValue(Response.json([]));
    Object.defineProperty(window, "matchMedia", {
      configurable: true,
      value: (query: string) => ({
        matches: false,
        media: query,
        addEventListener: () => undefined,
        removeEventListener: () => undefined,
      }),
    });
  });

  it("links the five build sections and marks the current one", () => {
    renderShell("/b/b1/skills");

    const tabs = within(screen.getByRole("navigation", { name: "Build sections" }));
    expect(
      tabs.getAllByRole("link").map((link) => [link.textContent, link.getAttribute("href")]),
    ).toEqual([
      ["Tree", "/b/b1/tree"],
      ["Skills", "/b/b1/skills"],
      ["Items", "/b/b1/items"],
      ["Calcs", "/b/b1/calcs"],
      ["Config", "/b/b1/config"],
    ]);
    expect(tabs.getByRole("link", { name: "Skills" })).toHaveAttribute("aria-current", "page");
    expect(tabs.getByRole("link", { name: "Tree" })).not.toHaveAttribute("aria-current");
  });

  it.each(["/", "/about", "/new/class"])("hides the build sections on %s", (path) => {
    renderShell(path);

    expect(screen.queryByRole("navigation", { name: "Build sections" })).not.toBeInTheDocument();
  });

  it("puts the skip link first and the build sections before the actions", () => {
    renderShell("/b/b1");

    const order = [
      screen.getByRole("link", { name: "Skip to content" }),
      screen.getByRole("link", { name: "theory-craft" }),
      screen.getByRole("link", { name: "Tree" }),
      screen.getByRole("button", { name: "Search" }),
    ];
    order.reduce((before, after) => {
      expect(before.compareDocumentPosition(after) & Node.DOCUMENT_POSITION_FOLLOWING).toBe(
        Node.DOCUMENT_POSITION_FOLLOWING,
      );
      return after;
    });
  });

  it("goes to a build section with g then its key", () => {
    renderShell("/b/b1");

    key("g");
    key("c");

    expect(location()).toHaveTextContent("At /b/b1/calcs");
  });

  it("starts a new build on the n key", () => {
    renderShell("/");

    key("n");

    expect(location()).toHaveTextContent("At /new/class");
  });

  it("ignores single-key shortcuts typed into a text field", () => {
    renderShell("/");
    const field = document.createElement("input");
    document.body.append(field);

    key("n", field);

    expect(location()).toHaveTextContent("At /");
    field.remove();
  });

  it("opens the shortcuts dialog on ?", () => {
    renderShell("/");

    key("?");

    expect(screen.getByRole("dialog", { name: "Keyboard shortcuts" })).toBeVisible();
    expect(screen.getByRole("row", { name: /Go to Tree$/ })).toBeInTheDocument();
  });

  it("stops single-key shortcuts once they are turned off in the dialog", () => {
    renderShell("/");
    key("?");
    const dialog = screen.getByRole("dialog", { name: "Keyboard shortcuts" });

    fireEvent.click(within(dialog).getByRole("checkbox", { name: "Single-key shortcuts" }));
    fireEvent.click(within(dialog).getByRole("button", { name: "Close" }));
    key("n");

    expect(location()).toHaveTextContent("At /");
  });

  it("reopens the dialog from the status bar once single-key shortcuts are off, to turn them on", () => {
    renderShell("/");
    key("?");
    const toggle = () => screen.getByRole("checkbox", { name: "Single-key shortcuts" });
    fireEvent.click(toggle());
    fireEvent.click(screen.getByRole("button", { name: "Close" }));
    key("?");
    expect(screen.queryByRole("dialog", { name: "Keyboard shortcuts" })).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Keyboard shortcuts" }));
    expect(toggle()).not.toBeChecked();
    fireEvent.click(toggle());
    fireEvent.click(screen.getByRole("button", { name: "Close" }));
    key("n");

    expect(location()).toHaveTextContent("At /new/class");
  });
});
