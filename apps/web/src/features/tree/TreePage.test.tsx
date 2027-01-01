import { fireEvent, render, screen, within } from "@testing-library/react";
import { MemoryRouter, Route, Routes } from "react-router";
import type { StoreApi } from "zustand";
import { afterEach, describe, expect, it, vi } from "vitest";

import type { EngineClient } from "../../engine/Engine.ts";
import { EngineError } from "../../engine/EngineError.ts";
import { BuildPage } from "../build/BuildPage.tsx";
import {
  type BuildState,
  BuildStoreProvider,
  type ImportedBuild,
  type NewBuild,
  createBuildStore,
} from "../../stores/build.tsx";
import { CALC_RESULT, TREE, WITCH, fakeEngine } from "../../test/fakeEngine.ts";
import type { TreeModel } from "./render/model.ts";
import type { TreeControllerDeps } from "./render/TreeController.ts";
import type { CreateTreeRenderer } from "./TreeCanvas.tsx";
import { TreePage, TreeScreen } from "./TreePage.tsx";

const NEW_BUILD: NewBuild = {
  id: "n1",
  origin: "new",
  name: "Fire witch",
  input: { format: "xml", text: "<PathOfBuilding2/>" },
  result: CALC_RESULT,
  createdAt: 0,
  character: { className: "Witch", ascendancyName: "Infernalist", level: 50 },
  allocated: new Set([WITCH.startNode, 32699]),
};

const IMPORTED: ImportedBuild = {
  id: "i1",
  origin: "import",
  input: { format: "code", text: "eJw" },
  result: CALC_RESULT,
  createdAt: 0,
};

const CRASHED = new EngineError({ source: "worker", kind: "crashed" });

function recordingFactory(): {
  readonly create: CreateTreeRenderer;
  readonly calls: TreeControllerDeps[];
} {
  const calls: TreeControllerDeps[] = [];
  const create: CreateTreeRenderer = (deps) => {
    calls.push(deps);
    return Promise.resolve({ destroy: () => undefined });
  };
  return { create, calls };
}

function renderScreen(
  build: NewBuild | ImportedBuild,
  engine: EngineClient,
  create?: CreateTreeRenderer,
): StoreApi<BuildState> {
  const store = createBuildStore({ engine });
  render(
    <BuildStoreProvider store={store}>
      <MemoryRouter>
        <TreeScreen build={build} history={{}} {...(create === undefined ? {} : { create })} />
      </MemoryRouter>
    </BuildStoreProvider>,
  );
  return store;
}

afterEach(() => {
  vi.restoreAllMocks();
});

describe("TreeScreen", () => {
  it("captions the stage while the tree model loads", () => {
    renderScreen(NEW_BUILD, fakeEngine({ tree: () => new Promise<TreeModel>(() => undefined) }));

    expect(screen.getByRole("status")).toHaveTextContent("Drawing the passive tree…");
    expect(screen.getByRole("heading", { level: 1, name: "Passive tree" })).toBeInTheDocument();
    expect(screen.queryByRole("application", { name: "Passive tree" })).toBeNull();
  });

  it("draws the model with the new build's allocated nodes in the view store", async () => {
    const factory = recordingFactory();
    renderScreen(NEW_BUILD, fakeEngine(), factory.create);

    expect(await screen.findByRole("application", { name: "Passive tree" })).toBeInTheDocument();
    const deps = factory.calls.at(-1);
    expect(deps?.model).toBe(TREE);
    expect(deps?.store.getState().allocated).toEqual(new Set([WITCH.startNode, 32699]));
  });

  it("draws an imported build with nothing allocated and says why", async () => {
    const factory = recordingFactory();
    renderScreen(IMPORTED, fakeEngine(), factory.create);

    expect(await screen.findByRole("application", { name: "Passive tree" })).toBeInTheDocument();
    expect(factory.calls.at(-1)?.store.getState().allocated.size).toBe(0);
    expect(screen.getByRole("status")).toHaveTextContent(
      "Allocated passives of imported builds show in a later version.",
    );
  });

  it("offers Reload when the tree model fails and draws the tree once a retry loads it", async () => {
    let calls = 0;
    const engine = fakeEngine({
      tree: () => (++calls === 1 ? Promise.reject(CRASHED) : Promise.resolve(TREE)),
    });
    renderScreen(NEW_BUILD, engine, recordingFactory().create);

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent(
      "The passive tree data couldn't be loaded. Reload to try again.",
    );

    fireEvent.click(within(alert).getByRole("button", { name: "Reload" }));

    expect(await screen.findByRole("application", { name: "Passive tree" })).toBeInTheDocument();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(calls).toBe(2);
  });

  it("lists the allocated nodes by kind when the browser has no WebGL 2", async () => {
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(null);
    renderScreen(NEW_BUILD, fakeEngine());

    const list = await screen.findByRole("region", { name: "Allocated passives" });
    expect(
      screen.getByText("This browser can't draw the passive tree because WebGL 2 is unavailable."),
    ).toBeVisible();
    expect(within(list).getByRole("region", { name: "Class start" })).toHaveTextContent("WITCH");
    expect(within(list).getAllByRole("listitem")).toHaveLength(1);
  });
});

describe("TreePage", () => {
  async function openBuild(engine: EngineClient): Promise<StoreApi<BuildState>> {
    const store = createBuildStore({ engine, newId: () => "n1" });
    await store
      .getState()
      .createBuild({ classId: 1, ascendancy: "Witch1", level: 50, name: "Fire witch" });
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(null);
    return store;
  }

  function renderAt(store: StoreApi<BuildState>, path: string) {
    return render(
      <BuildStoreProvider store={store}>
        <MemoryRouter initialEntries={[path]}>
          <Routes>
            <Route path="/b/:buildId" element={<BuildPage />} />
            <Route path="/b/:buildId/tree" element={<TreePage />} />
          </Routes>
        </MemoryRouter>
      </BuildStoreProvider>,
    );
  }

  it("opens from the build page's Passive tree tile", async () => {
    renderAt(await openBuild(fakeEngine()), "/b/n1");

    fireEvent.click(screen.getByRole("link", { name: /Passive tree/ }));

    expect(await screen.findByRole("region", { name: "Allocated passives" })).toBeInTheDocument();
    expect(screen.getByRole("heading", { level: 1, name: "Passive tree" })).toBeInTheDocument();
  });

  it("loads the tree model once across visits", async () => {
    let loads = 0;
    const store = await openBuild(
      fakeEngine({
        tree: () => {
          loads += 1;
          return Promise.resolve(TREE);
        },
      }),
    );
    const first = renderAt(store, "/b/n1/tree");
    await screen.findByRole("region", { name: "Allocated passives" });
    first.unmount();

    renderAt(store, "/b/n1/tree");

    expect(await screen.findByRole("region", { name: "Allocated passives" })).toBeInTheDocument();
    expect(loads).toBe(1);
  });
});
