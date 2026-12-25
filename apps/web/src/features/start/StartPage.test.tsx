import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { MemoryRouter, Route, Routes } from "react-router";
import type { StoreApi } from "zustand";
import { describe, expect, it } from "vitest";

import type { ClassInfo } from "../../engine/contract.ts";
import { type BuildLibrary, createMemoryLibrary } from "../../lib/library/savedBuild.ts";
import { BuildStoreProvider, createBuildStore } from "../../stores/build.tsx";
import { LibraryStoreProvider, createLibraryStore } from "../../stores/library.tsx";
import { ART_MANIFEST, artFiles, loadedArtStore } from "../../test/classArt.ts";
import { WITCH, fakeEngine } from "../../test/fakeEngine.ts";
import { type ArtState, ArtStoreProvider } from "../../ui/art/artStore.tsx";
import { ImportPage } from "../import/ImportPage.tsx";
import type { Sample } from "../import/samples.ts";
import { type LoadSamples, StartPage } from "./StartPage.tsx";

const CODE = "eJytW1tz4joSfk5-hctb5-nUBMh9TsGcIkAuVSHDYjKz";
const MONK: Sample = { id: "monk", label: "Monk", className: "Monk", level: 50, code: CODE };
const DRUID: ClassInfo = { ...WITCH, id: 2, name: "Druid", ascendancies: [] };

interface Setup {
  readonly samples?: LoadSamples;
  readonly art?: StoreApi<ArtState>;
  readonly classes?: readonly ClassInfo[];
  readonly library?: BuildLibrary;
}

function persistentLibrary(): BuildLibrary {
  return { ...createMemoryLibrary(), storage: () => Promise.resolve("persistent") };
}

function renderStart({
  samples = () => Promise.resolve([MONK]),
  art,
  classes = [WITCH],
  library = persistentLibrary(),
}: Setup = {}) {
  const store = createBuildStore({
    engine: fakeEngine({ classes: () => Promise.resolve(classes) }),
  });
  const routes = (
    <MemoryRouter>
      <Routes>
        <Route path="/" element={<StartPage loadSamples={samples} />} />
        <Route path="/import" element={<ImportPage />} />
        <Route path="/new/class" element={<p>Class step</p>} />
      </Routes>
    </MemoryRouter>
  );
  render(
    <BuildStoreProvider store={store}>
      <LibraryStoreProvider store={createLibraryStore({ library })}>
        {art === undefined ? routes : <ArtStoreProvider store={art}>{routes}</ArtStoreProvider>}
      </LibraryStoreProvider>
    </BuildStoreProvider>,
  );
}

function paste(text: string, target: Element = document.body) {
  fireEvent.paste(target, { clipboardData: { getData: () => text } });
}

describe("StartPage", () => {
  it("offers each choice as one link with its title as a heading", async () => {
    renderStart();
    await screen.findByRole("heading", { name: "Or open an example" });

    const newBuild = screen.getByRole("link", { name: /^New build/ });
    expect(newBuild).toHaveAttribute("href", "/new/class");
    expect(within(newBuild).getByRole("heading", { level: 2 })).toHaveTextContent("New build");
    expect(screen.getByRole("link", { name: /^Import a build/ })).toHaveAttribute(
      "href",
      "/import",
    );
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent("Plan your build");
  });

  it("opens Import with a pasted build code filled in", async () => {
    renderStart();

    paste(`  ${CODE}\n`);

    expect(await screen.findByRole("heading", { name: "Import a build" })).toBeInTheDocument();
    expect(screen.getByRole("textbox", { name: "Build code or XML" })).toHaveValue(`  ${CODE}\n`);
    expect(screen.getByText("Path of Building code detected")).toBeInTheDocument();
  });

  it("ignores pasted text that is not a build", () => {
    renderStart();

    paste("hello there");

    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent("Plan your build");
  });

  it("starts a new build on the n key", async () => {
    renderStart();

    fireEvent.keyDown(document.body, { key: "n" });

    expect(await screen.findByText("Class step")).toBeInTheDocument();
  });

  it("lists the examples by class and level", async () => {
    renderStart();

    expect(await screen.findByRole("button", { name: "Monk Level 50 · example" })).toBeVisible();
  });

  it("says when the examples could not be loaded", async () => {
    renderStart({ samples: () => Promise.reject(new Error("offline")) });

    expect(await screen.findByText("Examples couldn't be loaded.")).toBeInTheDocument();
  });

  it("shows one plus tile and no art credit without class art", async () => {
    renderStart();
    await screen.findByRole("heading", { name: "Or open an example" });

    expect(document.querySelector("img")).toBeNull();
    expect(screen.queryByText(/Grinding Gear Games/)).toBeNull();
  });

  it("shows the medallion stack only once every medallion has loaded", async () => {
    const art = await loadedArtStore({
      ...ART_MANIFEST,
      items: { ...ART_MANIFEST.items, "class:Druid": artFiles("druid") },
    });
    renderStart({ art, classes: [WITCH, DRUID], samples: () => Promise.resolve([]) });
    const link = screen.getByRole("link", { name: /^New build/ });
    await waitFor(() => {
      expect(link.querySelectorAll("img")).toHaveLength(2);
    });

    link.querySelectorAll("img").forEach((img) => fireEvent.load(img));

    expect(link.querySelectorAll("svg.lucide-plus")).toHaveLength(0);
    expect(screen.getByText(/Class art © Grinding Gear Games/)).toBeInTheDocument();
  });

  it("stacks only the classes the art has a medallion for", async () => {
    renderStart({
      art: await loadedArtStore(),
      classes: [WITCH, DRUID],
      samples: () => Promise.resolve([]),
    });
    const link = screen.getByRole("link", { name: /^New build/ });
    await waitFor(() => {
      expect(link.querySelectorAll("img")).toHaveLength(1);
    });
    const medallion = link.querySelector("img");
    if (medallion === null) throw new Error("no medallion rendered");
    expect(medallion.getAttribute("src")).toContain("witch-medallion");

    fireEvent.load(medallion);

    expect(link.querySelectorAll("svg.lucide-plus")).toHaveLength(0);
  });

  it("keeps the plus tile when a medallion fails", async () => {
    renderStart({ art: await loadedArtStore(), samples: () => Promise.resolve([]) });
    const link = screen.getByRole("link", { name: /^New build/ });
    await waitFor(() => {
      expect(link.querySelector("img")).not.toBeNull();
    });

    link.querySelectorAll("img").forEach((img) => fireEvent.error(img));

    expect(link.querySelectorAll("svg.lucide-plus")).toHaveLength(1);
  });
});

describe("StartPage library banner", () => {
  it("warns that builds last only for the tab when the library is session-only", async () => {
    renderStart({ library: createMemoryLibrary() });

    expect(await screen.findByText("This browser isn't letting us save builds")).toBeVisible();
  });
});
