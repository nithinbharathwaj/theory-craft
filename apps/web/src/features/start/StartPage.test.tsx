import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { MemoryRouter, Route, Routes } from "react-router";
import type { StoreApi } from "zustand";
import { describe, expect, it } from "vitest";

import type { ClassInfo } from "../../engine/contract.ts";
import {
  type BuildLibrary,
  type SavedBuild,
  createMemoryLibrary,
} from "../../lib/library/savedBuild.ts";
import { BuildStoreProvider, createBuildStore } from "../../stores/build.tsx";
import { LibraryStoreProvider, createLibraryStore } from "../../stores/library.tsx";
import { toastStore } from "../../ui/toast/toastStore.ts";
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
        <Route path="/b/:buildId" element={<p>Opened build</p>} />
      </Routes>
    </MemoryRouter>
  );
  render(
    <BuildStoreProvider store={store}>
      <LibraryStoreProvider store={createLibraryStore({ library, newId: () => "copy1" })}>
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

  it("shows the drop overlay while a file is dragged over the page and hides it on Esc", () => {
    renderStart();
    const files = { types: ["Files"], files: [] };

    fireEvent.dragEnter(document.body, { dataTransfer: files });
    expect(screen.getByText("Drop a .build, .json, .xml or .txt file")).toBeInTheDocument();
    fireEvent.keyDown(window, { key: "Escape" });

    expect(screen.queryByText("Drop a .build, .json, .xml or .txt file")).toBeNull();
  });

  it("opens Import with a dropped XML file read into the code area", async () => {
    renderStart();
    const xml = "<PathOfBuilding2/>";
    const dataTransfer = { types: ["Files"], files: [new File([xml], "build.xml")] };
    fireEvent.dragEnter(document.body, { dataTransfer });

    fireEvent.drop(document.body, { dataTransfer });

    expect(await screen.findByRole("heading", { name: "Import a build" })).toBeInTheDocument();
    expect(await screen.findByDisplayValue(xml)).toBeInTheDocument();
    expect(screen.queryByText("Drop a .build, .json, .xml or .txt file")).toBeNull();
  });

  it("ignores pasted text that is not a build", () => {
    renderStart();

    paste("hello there");

    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent("Plan your build");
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

describe("StartPage recent builds", () => {
  const SAVED: SavedBuild = {
    id: "n1",
    origin: "new",
    name: "Fire witch",
    character: { className: "Witch", ascendancyName: "Infernalist", level: 92 },
    input: { format: "code", text: CODE },
    createdAt: Date.now() - 3 * 3_600_000,
    updatedAt: Date.now() - 2 * 3_600_000,
  };
  const IMPORTED: SavedBuild = {
    id: "i1",
    origin: "import",
    input: { format: "code", text: CODE },
    createdAt: Date.now() - 86_400_000,
    updatedAt: Date.now() - 86_400_000,
  };

  async function libraryWith(...builds: SavedBuild[]): Promise<BuildLibrary> {
    const library = persistentLibrary();
    for (const build of builds) await library.put(build);
    return library;
  }

  async function recent() {
    return screen.findByRole("region", { name: "Recent builds" });
  }

  async function chooseAction(build: string, action: string) {
    const card = within(await recent())
      .getByRole("link", { name: build })
      .closest("li");
    if (card === null) throw new Error(`no card for ${build}`);
    fireEvent.click(within(card).getByRole("button", { name: `Actions for ${build}` }));
    fireEvent.click(within(card).getByRole("menuitem", { name: action }));
  }

  it("shows no Recent section and the full examples on a first visit", async () => {
    renderStart();

    expect(await screen.findByRole("button", { name: "Monk Level 50 · example" })).toBeVisible();
    expect(screen.queryByRole("region", { name: "Recent builds" })).toBeNull();
  });

  it("shows three skeletons while the library loads", () => {
    renderStart({
      library: {
        ...persistentLibrary(),
        list: () => new Promise<readonly SavedBuild[]>(() => undefined),
      },
    });

    const section = screen.getByRole("region", { name: "Recent builds" });
    expect(section).toHaveAttribute("aria-busy", "true");
    expect(within(section).getAllByRole("listitem")).toHaveLength(3);
  });

  it("lists saved builds newest first with their character and age, and collapses the examples", async () => {
    renderStart({ library: await libraryWith(IMPORTED, SAVED) });

    const links = within(await recent()).getAllByRole("link");
    expect(links.map((link) => link.getAttribute("href"))).toEqual(["/b/n1", "/b/i1"]);
    expect(links[0]).toHaveAccessibleName("Fire witch");
    expect(links[0]).toHaveAccessibleDescription(
      "Witch · Infernalist · Level 92 Edited 2 hours ago",
    );
    expect(links[1]).toHaveAccessibleName("Imported build");
    expect(links[1]).toHaveAccessibleDescription("Imported from a build code Edited 1 day ago");
    expect(await screen.findByRole("button", { name: "Monk" })).toBeVisible();
  });

  it("names a planner import and says where it came from", async () => {
    renderStart({ library: await libraryWith({ ...IMPORTED, name: "Plan", from: "planner" }) });

    const link = within(await recent()).getByRole("link");
    expect(link).toHaveAccessibleName("Plan");
    expect(link).toHaveAccessibleDescription("Imported from a planner file Edited 1 day ago");
  });

  it("shows only the six most recently edited builds", async () => {
    const builds = Array.from({ length: 7 }, (_, n) => ({
      ...SAVED,
      id: `n${String(n)}`,
      updatedAt: n,
    }));
    renderStart({ library: await libraryWith(...builds) });

    const links = within(await recent()).getAllByRole("link");
    expect(links.map((link) => link.getAttribute("href"))).toEqual([
      "/b/n6",
      "/b/n5",
      "/b/n4",
      "/b/n3",
      "/b/n2",
      "/b/n1",
    ]);
  });

  it("opens a build from its card menu", async () => {
    renderStart({ library: await libraryWith(SAVED) });

    await chooseAction("Fire witch", "Open");

    expect(await screen.findByText("Opened build")).toBeInTheDocument();
  });

  it("duplicates a build into a named copy", async () => {
    renderStart({ library: await libraryWith(SAVED) });

    await chooseAction("Fire witch", "Duplicate");

    expect(
      await within(await recent()).findByRole("link", { name: "Fire witch (copy)" }),
    ).toHaveAttribute("href", "/b/copy1");
  });

  it("copies a build's code from its card menu", async () => {
    const copied: string[] = [];
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: {
        writeText: (text: string) => {
          copied.push(text);
          return Promise.resolve();
        },
      },
    });
    renderStart({ library: await libraryWith(SAVED) });

    await chooseAction("Fire witch", "Export code");

    await waitFor(() => {
      expect(copied).toEqual([CODE]);
    });
    expect(toastStore().getState().items.at(-1)).toMatchObject({ title: "Build code copied" });
    Reflect.deleteProperty(navigator, "clipboard");
  });

  it("deletes a build only after the confirmation", async () => {
    const library = await libraryWith(SAVED, IMPORTED);
    renderStart({ library });

    await chooseAction("Fire witch", "Delete…");
    const dialog = screen.getByRole("dialog", { name: "Delete Fire witch?" });
    expect(dialog).toHaveAccessibleDescription("This can't be undone.");
    expect(within(dialog).getByRole("button", { name: "Cancel" })).toHaveFocus();
    fireEvent.click(within(dialog).getByRole("button", { name: "Delete" }));

    await waitFor(async () => {
      expect(await library.get("n1")).toBeUndefined();
    });
    expect(within(await recent()).queryByRole("link", { name: "Fire witch" })).toBeNull();
    expect(screen.queryByRole("dialog")).toBeNull();
    await waitFor(() => {
      expect(screen.getByRole("link", { name: "Imported build" })).toHaveFocus();
    });
  });

  it("moves focus to the previous card after deleting the last one", async () => {
    renderStart({ library: await libraryWith(SAVED, IMPORTED) });

    await chooseAction("Imported build", "Delete…");
    fireEvent.click(screen.getByRole("button", { name: "Delete" }));

    await waitFor(() => {
      expect(screen.getByRole("link", { name: "Fire witch" })).toHaveFocus();
    });
  });

  it("moves focus to the New build card after deleting the only build", async () => {
    renderStart({ library: await libraryWith(SAVED) });

    await chooseAction("Fire witch", "Delete…");
    fireEvent.click(screen.getByRole("button", { name: "Delete" }));

    await waitFor(() => {
      expect(screen.getByRole("link", { name: /^New build/ })).toHaveFocus();
    });
    expect(screen.queryByRole("region", { name: "Recent builds" })).toBeNull();
  });

  it("keeps a build when the deletion is cancelled", async () => {
    const library = await libraryWith(SAVED);
    renderStart({ library });

    await chooseAction("Fire witch", "Delete…");
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));

    expect(screen.queryByRole("dialog")).toBeNull();
    expect(await library.get("n1")).toEqual(SAVED);
  });

  it("warns that builds last only for the tab when the library is session-only", async () => {
    renderStart({ library: createMemoryLibrary() });

    expect(await screen.findByText("This browser isn't letting us save builds")).toBeVisible();
  });
});
