import { fireEvent, render, screen, within } from "@testing-library/react";
import { MemoryRouter, Route, Routes } from "react-router";
import type { StoreApi } from "zustand";
import { describe, expect, it } from "vitest";

import type { CalcResult, Diagnostic, Output } from "../../engine/contract.ts";
import {
  BuildStoreProvider,
  type ImportedBuild,
  type LoadedBuild,
  type NewBuild,
  createBuildStore,
} from "../../stores/build.tsx";
import { ART_BASE, loadedArtStore } from "../../test/classArt.ts";
import { createMemoryLibrary } from "../../lib/library/savedBuild.ts";
import { EngineError } from "../../engine/EngineError.ts";
import { fakeEngine } from "../../test/fakeEngine.ts";
import { toastStore } from "../../ui/toast/toastStore.ts";
import { type ArtState, ArtStoreProvider } from "../../ui/art/artStore.tsx";
import { BuildOverview, BuildPage } from "./BuildPage.tsx";

const OUTPUT: Output = {
  Str: 7,
  Dex: 11,
  Int: 11,
  Life: 1195,
  Mana: 424,
  Spirit: 100,
  EnergyShield: 0,
  Evasion: 7,
  Armour: 0,
  FireResist: -50,
  FireResistOverCap: 0,
  MissingFireResist: 125,
  ColdResist: 79,
  ColdResistOverCap: 21,
  MissingColdResist: 0,
  LightningResist: 75,
  LightningResistOverCap: 0,
  MissingLightningResist: 0,
  ChaosResist: 0,
  ChaosResistOverCap: 0,
  MissingChaosResist: 75,
};

const WARNING: Diagnostic = {
  severity: "warning",
  code: "unparsed-mod",
  message: "Unsupported line: 10% increased Wobble",
};

function result(diagnostics: Diagnostic[] = []): CalcResult {
  return { output: OUTPUT, diagnostics, timings: { totalMs: 3.4 } };
}

const NEW_BUILD: NewBuild = {
  id: "n1",
  origin: "new",
  name: "Fire witch",
  input: { format: "xml", text: "<PathOfBuilding2/>" },
  result: result(),
  createdAt: Date.now(),
  character: { className: "Witch", ascendancyName: "Infernalist", level: 50 },
};

const IMPORTED: ImportedBuild = {
  id: "i1",
  origin: "import",
  input: { format: "code", text: "eJw" },
  result: result([WARNING]),
  createdAt: Date.now() - 5 * 60_000,
};

interface Setup {
  readonly build?: LoadedBuild;
  readonly loading?: boolean;
  readonly art?: StoreApi<ArtState>;
}

function renderOverview({ build = NEW_BUILD, loading = false, art }: Setup = {}) {
  const page = (
    <MemoryRouter>
      <BuildOverview
        build={build}
        result={loading ? undefined : build.result}
        engine="wasm"
        history={{}}
      />
    </MemoryRouter>
  );
  render(
    <BuildStoreProvider store={createBuildStore({ engine: fakeEngine() })}>
      {art === undefined ? page : <ArtStoreProvider store={art}>{page}</ArtStoreProvider>}
    </BuildStoreProvider>,
  );
}

function tile(name: string): HTMLElement {
  return screen.getByRole("region", { name });
}

describe("BuildOverview", () => {
  it("names a new build in the h1, labels the identity tile with it and sets the title", () => {
    renderOverview();

    const heading = screen.getByRole("heading", { level: 1, name: "Fire witch" });
    expect(tile("Fire witch")).toContainElement(heading);
    expect(heading).toHaveFocus();
    expect(document.title).toBe("Fire witch · theory-craft");
    const chips = within(screen.getByRole("list", { name: "Character" })).getAllByRole("listitem");
    expect(chips.map((chip) => chip.textContent)).toEqual(["Witch", "Infernalist", "Level 50"]);
    expect(screen.getByText("Created just now")).toBeInTheDocument();
  });

  it("links Edit character to the details step with the current choices", () => {
    renderOverview();

    expect(screen.getByRole("link", { name: "Edit character" })).toHaveAttribute(
      "href",
      "/new/details?class=witch&ascendancy=infernalist&level=50&edit=n1",
    );
  });

  it("chips a build without an ascendancy as No ascendancy", () => {
    renderOverview({
      build: { ...NEW_BUILD, character: { className: "Witch", ascendancyName: null, level: 1 } },
    });

    expect(screen.getByRole("link", { name: "Edit character" })).toHaveAttribute(
      "href",
      "/new/details?class=witch&ascendancy=later&level=1&edit=n1",
    );
    expect(screen.getByText("No ascendancy")).toBeInTheDocument();
  });

  it("shows an imported build by name only, with Edit character disabled and explained", () => {
    renderOverview({ build: IMPORTED });

    expect(screen.getByRole("heading", { level: 1, name: "Imported build" })).toBeVisible();
    expect(screen.queryByRole("list", { name: "Character" })).toBeNull();
    expect(screen.getByText("Imported 5 minutes ago")).toBeInTheDocument();
    const edit = screen.getByRole("button", { name: "Edit character" });
    expect(edit).toHaveAttribute("aria-disabled", "true");
    expect(edit).toHaveAccessibleDescription(
      "Editing imported builds comes with the passive tree.",
    );
  });

  it("titles an imported build with its saved name", () => {
    renderOverview({ build: { ...IMPORTED, name: "Plan", from: "planner" } });

    expect(screen.getByRole("heading", { level: 1, name: "Plan" })).toBeVisible();
  });

  it("reports no problems with the timing and the engine", () => {
    renderOverview();

    const diagnostics = tile("Diagnostics");
    expect(diagnostics).toHaveAttribute("id", "diagnostics");
    expect(diagnostics).toHaveTextContent("0 problems");
    expect(within(diagnostics).getByRole("heading", { name: "No problems found" })).toBeVisible();
    expect(diagnostics).toHaveTextContent("Calculated in 3 ms · WASM engine");
    expect(within(diagnostics).queryByRole("button", { name: "View all" })).toBeNull();
  });

  it("leads with the first diagnostic and reveals all of them on View all", () => {
    renderOverview({ build: IMPORTED });

    const diagnostics = tile("Diagnostics");
    expect(within(diagnostics).getByRole("heading", { name: "1 warning" })).toBeVisible();
    expect(diagnostics).toHaveTextContent(WARNING.message);
    expect(within(diagnostics).queryByText("unparsed-mod")).not.toBeVisible();

    fireEvent.click(within(diagnostics).getByRole("button", { name: "View all" }));

    expect(within(diagnostics).getByRole("button", { name: "Hide" })).toHaveAttribute(
      "aria-expanded",
      "true",
    );
    expect(within(diagnostics).getByText("unparsed-mod")).toBeVisible();
  });

  it("opens and focuses the full list when the page arrives at #diagnostics", () => {
    window.location.hash = "#diagnostics";
    try {
      renderOverview({ build: IMPORTED });

      const list = screen.getByRole("group", { name: "All diagnostics" });
      expect(list).toBeVisible();
      expect(list).toHaveFocus();
    } finally {
      window.location.hash = "";
    }
  });

  it("opens and focuses the full list when a Show diagnostics link is followed", () => {
    renderOverview({ build: IMPORTED });
    expect(screen.queryByRole("group", { name: "All diagnostics" })).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "Limited support" }));
    fireEvent.click(screen.getByRole("link", { name: "Show diagnostics" }));

    const list = screen.getByRole("group", { name: "All diagnostics" });
    expect(list).toBeVisible();
    expect(list).toHaveFocus();
  });

  it("explains what is supported from the Coming next tile", () => {
    renderOverview();

    const coming = tile("Coming next");
    expect(coming).toHaveTextContent("Passive treeComing in a later version");
    const toggle = within(coming).getByRole("button", { name: "What’s supported" });
    expect(within(coming).getByText(/calculates attributes/)).not.toBeVisible();

    fireEvent.click(toggle);

    expect(within(coming).getByText(/calculates attributes/)).toBeVisible();
  });

  it("keeps the identity and shows busy tile skeletons while calculating", () => {
    renderOverview({ loading: true });

    expect(screen.getByRole("heading", { level: 1, name: "Fire witch" })).toBeVisible();
    for (const name of ["Resistances", "Attributes", "Defences", "Diagnostics", "Pools"]) {
      expect(tile(name)).toHaveAttribute("aria-busy", "true");
      expect(tile(name)).toHaveTextContent("Loading");
    }
    expect(screen.queryByText(/of 4/)).toBeNull();
    expect(screen.getByRole("complementary", { name: "Build stats" })).toHaveTextContent(
      "Calculating…",
    );
  });

  it("shows the ascendancy card art behind the identity once the classes load", async () => {
    renderOverview({ art: await loadedArtStore() });

    const identity = tile("Fire witch");
    const images = await within(identity).findAllByRole("presentation", { hidden: true });
    expect(images.map((image) => image.getAttribute("src"))).toEqual([
      `${ART_BASE}art/pob-0ed218c5/infernalist-card-480.0000000000000002.webp`,
      `${ART_BASE}art/pob-0ed218c5/infernalist-medallion-192.0000000000000004.webp`,
    ]);
  });

  it("shows no art for an imported build", async () => {
    renderOverview({ build: IMPORTED, art: await loadedArtStore() });

    expect(tile("Imported build").querySelector("img")).toBeNull();
  });
});

describe("BuildPage", () => {
  async function renderRoute(engine = fakeEngine()) {
    const library = createMemoryLibrary();
    await library.put({
      id: "n1",
      origin: "new",
      name: "Fire witch",
      character: NEW_BUILD.character,
      input: NEW_BUILD.input,
      createdAt: NEW_BUILD.createdAt,
      updatedAt: NEW_BUILD.createdAt,
    });
    return (path: string) =>
      render(
        <BuildStoreProvider store={createBuildStore({ engine, library })}>
          <MemoryRouter initialEntries={[path]}>
            <Routes>
              <Route path="/" element={<p>Start page</p>} />
              <Route path="/b/:buildId" element={<BuildPage />} />
            </Routes>
          </MemoryRouter>
        </BuildStoreProvider>,
      );
  }

  function lastToast() {
    return toastStore().getState().items.at(-1);
  }

  it("opens a build saved in this browser from its URL", async () => {
    (await renderRoute())("/b/n1");

    expect(screen.getByRole("status")).toHaveTextContent("Opening the build…");
    expect(await screen.findByRole("heading", { level: 1, name: "Fire witch" })).toBeVisible();
  });

  it("sends an id this browser has not saved to Start with a toast", async () => {
    (await renderRoute())("/b/unknown");

    expect(await screen.findByText("Start page")).toBeVisible();
    expect(lastToast()).toMatchObject({
      tone: "info",
      title: "That build isn't saved in this browser.",
    });
  });

  it("sends a saved build the engine cannot calculate to Start with an error toast", async () => {
    const corrupt = new EngineError({ source: "build", error: { kind: "Corrupt" } });
    (await renderRoute(fakeEngine({ calculate: () => Promise.reject(corrupt) })))("/b/n1");

    expect(await screen.findByText("Start page")).toBeVisible();
    expect(lastToast()).toMatchObject({ tone: "error", title: "That build couldn't be opened." });
  });
});
