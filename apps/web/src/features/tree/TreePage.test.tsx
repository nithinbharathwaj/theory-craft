import { act, fireEvent, render, screen, within } from "@testing-library/react";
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
import type { CalcResult, Comparison, TreeChange } from "../../engine/contract.ts";
import { NUMBER } from "../../styles/tokens.ts";
import { type TreeModel, type TreeNode, buildTreeModel } from "./render/model.ts";
import type { TreeControllerDeps } from "./render/TreeController.ts";
import type { CreateTreeRenderer } from "./TreeCanvas.tsx";
import { TreePage, TreeScreen } from "./TreePage.tsx";

function allocating(...nodes: readonly (readonly [number, number | null])[]): CalcResult {
  return {
    ...CALC_RESULT,
    allocatedNodes: nodes.map(([node, weaponSet]) => ({ node, weaponSet })),
  };
}

const NEW_BUILD: NewBuild = {
  id: "n1",
  origin: "new",
  name: "Fire witch",
  input: { format: "xml", text: "<PathOfBuilding2/>" },
  result: allocating([WITCH.startNode, null], [32699, null]),
  createdAt: 0,
  character: { className: "Witch", ascendancyName: "Infernalist", level: 50 },
};

const IMPORTED: ImportedBuild = {
  id: "i1",
  origin: "import",
  input: { format: "code", text: "eJw" },
  result: allocating([WITCH.startNode, null], [44871, 1]),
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

  it("draws an imported build's allocated nodes, weapon-set nodes included", async () => {
    const factory = recordingFactory();
    renderScreen(IMPORTED, fakeEngine(), factory.create);

    expect(await screen.findByRole("application", { name: "Passive tree" })).toBeInTheDocument();
    expect(factory.calls.at(-1)?.store.getState().allocated).toEqual(
      new Set([WITCH.startNode, 44871]),
    );
    expect(
      screen.queryByText("Allocated passives of imported builds show in a later version."),
    ).toBeNull();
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

describe("TreeScreen interaction", () => {
  function small(id: number, name: string): TreeNode {
    return {
      id,
      position: { x: id, y: 0 },
      kind: "small",
      hasEffectArt: false,
      group: 1,
      name,
      ascendancy: null,
      art: { icon: null, overlay: null, effect: null },
      unlockConstraint: [],
      classes: [],
      variants: [],
      variantRequirement: null,
      stats: [],
    };
  }

  const MODEL = buildTreeModel([...TREE.nodes, small(2, "Life"), small(3, "Mana")], []);
  const START = String(WITCH.startNode);
  const XML = `<PathOfBuilding2><Tree activeSpec="1"><Spec nodes="${START},2"><Overrides/></Spec></Tree></PathOfBuilding2>`;
  const BEFORE = allocating([2, 1], [WITCH.startNode, null]);
  const AFTER = allocating([2, 1], [3, null], [WITCH.startNode, null]);
  const AT = { x: 40, y: 50 };
  const EDITED = '<PathOfBuilding2 edited="1"/>';

  async function openTree(overrides: Parameters<typeof fakeEngine>[0] = {}) {
    const results = [BEFORE, AFTER];
    const calculated: string[] = [];
    const engine = fakeEngine({
      tree: () => Promise.resolve(MODEL),
      calculate: (input) => {
        calculated.push(input.text);
        return Promise.resolve(results.shift() ?? AFTER);
      },
      ...overrides,
    });
    const store = createBuildStore({ engine, newId: () => "i1" });
    await store.getState().importBuild({ format: "xml", text: XML });
    const factory = recordingFactory();
    render(
      <BuildStoreProvider store={store}>
        <MemoryRouter initialEntries={["/b/i1/tree"]}>
          <Routes>
            <Route path="/b/:buildId/tree" element={<TreePage create={factory.create} />} />
          </Routes>
        </MemoryRouter>
      </BuildStoreProvider>,
    );
    await screen.findByRole("application", { name: "Passive tree" });
    const deps = factory.calls.at(-1);
    if (deps === undefined) throw new Error("the renderer was never created");
    return { deps, calculated };
  }

  it("hovering an unallocated node previews its path and says what it takes", async () => {
    const { deps } = await openTree({ treePath: () => Promise.resolve({ path: [3] }) });

    act(() => {
      deps.onHover?.({ node: 3, at: AT });
    });

    const tooltip = await screen.findByRole("tooltip");
    expect(tooltip).toHaveTextContent("Passive");
    expect(tooltip).toHaveTextContent("Mana");
    expect(await within(tooltip).findByText("Takes 1 point")).toBeInTheDocument();
    expect(within(tooltip).getByText("Click to allocate")).toBeInTheDocument();
    expect(deps.store.getState().preview).toEqual({ kind: "path", nodes: new Set([3]) });
  });

  it("hovering an allocated weapon-set node previews what its removal frees", async () => {
    const { deps } = await openTree({
      editTree: (_, edit) => {
        expect(edit).toEqual({ kind: "dealloc", node: 2 });
        return Promise.resolve({ ops: [{ op: "dealloc", node_id: 2 }] });
      },
    });

    act(() => {
      deps.onHover?.({ node: 2, at: AT });
    });

    const tooltip = await screen.findByRole("tooltip");
    expect(await within(tooltip).findByText("Frees 1 point")).toBeInTheDocument();
    expect(within(tooltip).getByText("Allocated in weapon set 1")).toBeInTheDocument();
    expect(within(tooltip).getByText("Click to remove")).toBeInTheDocument();
    expect(deps.store.getState().preview).toEqual({ kind: "removal", nodes: new Set([2]) });
  });

  it("a node no path reaches says so and previews nothing", async () => {
    const { deps } = await openTree({ treePath: () => Promise.resolve({ path: null }) });

    act(() => {
      deps.onHover?.({ node: 3, at: AT });
    });

    expect(
      await within(await screen.findByRole("tooltip")).findByText(
        "No path from your allocated passives",
      ),
    ).toBeInTheDocument();
    expect(deps.store.getState().preview).toEqual({ kind: "none" });
  });

  it("a hover the engine refuses shows the fault in the tooltip", async () => {
    const refused = new EngineError({
      source: "build",
      error: { kind: "InvalidOp", fault: "Unmodelled" },
    });
    const { deps } = await openTree({ treePath: () => Promise.reject(refused) });

    act(() => {
      deps.onHover?.({ node: 3, at: AT });
    });

    expect(
      await within(await screen.findByRole("tooltip")).findByText(
        "This build has a passive or jewel that changes how paths work, which isn't supported yet.",
      ),
    ).toBeInTheDocument();
  });

  it("hovering an unallocated node shows the stat changes of allocating it in the tooltip and the sidebar", async () => {
    const asked: [string, readonly TreeChange[]][] = [];
    const compared: [string, string][] = [];
    const { deps } = await openTree({
      treePath: () => Promise.resolve({ path: [3] }),
      editXml: (xml, edits) => {
        asked.push([xml, edits]);
        return Promise.resolve({ xml: EDITED });
      },
      diff: (base, candidate) => {
        compared.push([base, candidate]);
        const deltas = [{ stat: "Life", base: 100, compare: 112 }];
        return Promise.resolve({ deltas, result: { ...AFTER, output: { Life: 112 } } });
      },
    });

    act(() => {
      deps.onHover?.({ node: 3, at: AT });
    });

    const tooltip = await screen.findByRole("tooltip");
    const name = "Total Life increases by 12, 12.0 percent, better";
    expect(await within(tooltip).findByRole("img", { name })).toHaveTextContent("+12 (+12.0%)");
    expect(within(tooltip).getByText("Total Life")).toBeInTheDocument();
    const sidebar = screen.getByRole("complementary", { name: "Build stats" });
    expect(within(sidebar).getByRole("img", { name })).toBeInTheDocument();
    expect(asked).toEqual([[XML, [{ kind: "alloc", node: 3 }]]]);
    expect(compared).toEqual([[XML, EDITED]]);
  });

  it("hovering an allocated node previews its removal and says when nothing changes", async () => {
    const asked: (readonly TreeChange[])[] = [];
    const { deps } = await openTree({
      editTree: () => Promise.resolve({ ops: [{ op: "dealloc", node_id: 2 }] }),
      editXml: (xml, edits) => {
        asked.push(edits);
        return Promise.resolve({ xml });
      },
    });

    act(() => {
      deps.onHover?.({ node: 2, at: AT });
    });

    const tooltip = await screen.findByRole("tooltip");
    expect(
      await within(tooltip).findByText("No changes from removing this passive"),
    ).toBeInTheDocument();
    expect(asked).toEqual([[{ kind: "dealloc", node: 2 }]]);
  });

  it("a preview that resolves after a later hover's does not replace the later hover's deltas", async () => {
    const pending: ((comparison: Comparison) => void)[] = [];
    const { deps } = await openTree({
      treePath: () => Promise.resolve({ path: [3] }),
      editTree: () => Promise.resolve({ ops: [{ op: "dealloc", node_id: 2 }] }),
      diff: () =>
        new Promise((resolve) => {
          pending.push(resolve);
        }),
    });
    const life = (compare: number): Comparison => ({
      deltas: [{ stat: "Life", base: 100, compare }],
      result: { ...AFTER, output: { Life: compare } },
    });
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      const hover = async (node: number) => {
        act(() => {
          deps.onHover?.({ node, at: AT });
        });
        await act(() => vi.advanceTimersByTimeAsync(NUMBER["motion.tree.hoverDebounceMs"]));
      };
      await hover(3);
      await hover(2);
      const [first, second] = pending;
      if (first === undefined || second === undefined) throw new Error("expected two previews");

      await act(async () => {
        second(life(95));
        await Promise.resolve();
      });
      await act(async () => {
        first(life(112));
        await Promise.resolve();
      });

      const sidebar = screen.getByRole("complementary", { name: "Build stats" });
      expect(
        within(sidebar).getByRole("img", { name: /^Total Life decreases by 5,/ }),
      ).toBeVisible();
      expect(screen.queryByRole("img", { name: /^Total Life increases/ })).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });

  it("a preview the engine cannot calculate says so and marks no row", async () => {
    const refused = new EngineError({ source: "build", error: { kind: "Corrupt" } });
    const { deps } = await openTree({
      treePath: () => Promise.resolve({ path: [3] }),
      diff: () => Promise.reject(refused),
    });
    vi.spyOn(globalThis, "reportError").mockImplementation(() => undefined);

    act(() => {
      deps.onHover?.({ node: 3, at: AT });
    });

    const tooltip = await screen.findByRole("tooltip");
    expect(await within(tooltip).findByText("Couldn't preview this change")).toBeInTheDocument();
    expect(screen.queryByRole("img", { name: /increases|decreases/ })).toBeNull();
  });

  it("leaving the nodes clears the tooltip and the preview", async () => {
    const { deps } = await openTree({ treePath: () => Promise.resolve({ path: [3] }) });
    act(() => {
      deps.onHover?.({ node: 3, at: AT });
    });
    await within(await screen.findByRole("tooltip")).findByText("Takes 1 point");

    act(() => {
      deps.onHover?.(null);
    });

    expect(screen.queryByRole("tooltip")).toBeNull();
    expect(deps.store.getState().preview).toEqual({ kind: "none" });
  });

  it("clicking an unallocated node has the engine allocate its path and draws the recalculated allocation", async () => {
    const asked: [string, readonly TreeChange[]][] = [];
    const { deps, calculated } = await openTree({
      editXml: (xml, edits) => {
        asked.push([xml, edits]);
        return Promise.resolve({ xml: EDITED });
      },
    });

    act(() => {
      deps.onActivate?.(3);
    });

    await vi.waitFor(() => {
      expect(deps.store.getState().allocated).toEqual(new Set([2, 3, WITCH.startNode]));
    });
    expect(asked).toEqual([[XML, [{ kind: "alloc", node: 3 }]]]);
    expect(calculated[1]).toBe(EDITED);
  });

  it("clicking an allocated node asks the engine to remove it", async () => {
    const asked: (readonly TreeChange[])[] = [];
    const { deps } = await openTree({
      editXml: (_, edits) => {
        asked.push(edits);
        return Promise.resolve({ xml: EDITED });
      },
    });

    act(() => {
      deps.onActivate?.(2);
    });

    await vi.waitFor(() => {
      expect(asked).toEqual([[{ kind: "dealloc", node: 2 }]]);
    });
  });

  it("a refused click explains the fault in an alert that Dismiss clears", async () => {
    const refused = new EngineError({
      source: "build",
      error: { kind: "InvalidOp", fault: "Locked" },
    });
    const { deps, calculated } = await openTree({ editXml: () => Promise.reject(refused) });

    act(() => {
      deps.onActivate?.(3);
    });

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("Couldn't allocate Mana");
    expect(alert).toHaveTextContent(
      "This passive is locked. Allocate the passives it needs, or choose the variant it needs, first.",
    );
    expect(calculated).toHaveLength(1);
    expect(deps.store.getState().allocated).toEqual(new Set([2, WITCH.startNode]));

    fireEvent.click(within(alert).getByRole("button", { name: "Dismiss" }));

    expect(screen.queryByRole("alert")).toBeNull();
  });
});

describe("TreeScreen ascendancy", () => {
  function witchEngine(overrides: Parameters<typeof fakeEngine>[0] = {}) {
    const asked: (readonly TreeChange[])[] = [];
    let ascendancy: string | null = "Witch1";
    const engine = fakeEngine({
      treeSpec: () => Promise.resolve({ classId: 1, ascendancy }),
      editXml: (xml, edits) => {
        asked.push(edits);
        for (const edit of edits) if (edit.kind === "setAscendancy") ascendancy = edit.ascendancy;
        return Promise.resolve({ xml });
      },
      ...overrides,
    });
    return { engine, asked };
  }

  async function openWitch(engine: EngineClient) {
    const store = createBuildStore({ engine, newId: () => "n1" });
    await store
      .getState()
      .createBuild({ classId: 1, ascendancy: "Witch1", level: 50, name: "Fire witch" });
    render(
      <BuildStoreProvider store={store}>
        <MemoryRouter initialEntries={["/b/n1/tree"]}>
          <Routes>
            <Route
              path="/b/:buildId/tree"
              element={<TreePage create={recordingFactory().create} />}
            />
          </Routes>
        </MemoryRouter>
      </BuildStoreProvider>,
    );
    const select = await screen.findByRole("combobox", { name: "Ascendancy" });
    select.focus();
    return { store, select };
  }

  function choose(select: HTMLElement, name: string) {
    fireEvent.click(select);
    fireEvent.click(screen.getByRole("option", { name }));
  }

  it("shows the class and the engine's ascendancy, and changes it through the engine", async () => {
    const { engine, asked } = witchEngine();
    const { store, select } = await openWitch(engine);
    expect(screen.getByText("Witch")).toBeInTheDocument();
    expect(select).toHaveTextContent("Infernalist");

    choose(select, "Blood Mage");

    await vi.waitFor(() => {
      expect(select).toHaveTextContent("Blood Mage");
    });
    expect(asked).toEqual([[{ kind: "setAscendancy", ascendancy: "Witch2" }]]);
    expect(store.getState().build).toMatchObject({ character: { ascendancyName: "Blood Mage" } });
  });

  it("stays focused and aria-disabled while the change runs, then shows the new ascendancy", async () => {
    const finishes: (() => void)[] = [];
    const { engine, asked } = witchEngine();
    const { select } = await openWitch(
      fakeEngine({
        ...engine,
        editXml: (xml, edits) =>
          new Promise((resolve) => {
            finishes.push(() => {
              resolve(engine.editXml(xml, edits));
            });
          }),
      }),
    );

    choose(select, "Blood Mage");

    expect(select).toHaveAttribute("aria-disabled", "true");
    expect(select).toHaveFocus();
    fireEvent.click(select);
    expect(select).toHaveAttribute("aria-expanded", "false");
    await vi.waitFor(() => {
      expect(finishes).toHaveLength(1);
    });
    act(() => {
      finishes.forEach((finish) => {
        finish();
      });
    });
    await vi.waitFor(() => {
      expect(select).not.toHaveAttribute("aria-disabled");
    });
    expect(select).toHaveFocus();
    expect(select).toHaveTextContent("Blood Mage");
    expect(asked).toEqual([[{ kind: "setAscendancy", ascendancy: "Witch2" }]]);
  });

  it("explains an ascendancy change that fails and keeps the old one", async () => {
    let calls = 0;
    const { engine } = witchEngine({
      calculate: () => (++calls === 1 ? Promise.resolve(CALC_RESULT) : Promise.reject(CRASHED)),
    });
    const { select } = await openWitch(engine);

    choose(select, "No ascendancy");

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("Couldn't change the ascendancy");
    expect(alert).toHaveTextContent("The calculation engine crashed and was restarted.");
    expect(select).toHaveTextContent("Infernalist");
  });

  it("explains a class list that fails to load and offers no ascendancy choice", async () => {
    const reportError = vi.spyOn(globalThis, "reportError").mockImplementation(() => undefined);
    let calls = 0;
    const engine = fakeEngine({
      classes: () => (++calls === 1 ? Promise.resolve([WITCH]) : Promise.reject(CRASHED)),
    });
    const store = createBuildStore({ engine, newId: () => "n1" });
    await store
      .getState()
      .createBuild({ classId: 1, ascendancy: "Witch1", level: 50, name: "Fire witch" });
    render(
      <BuildStoreProvider store={store}>
        <MemoryRouter initialEntries={["/b/n1/tree"]}>
          <Routes>
            <Route
              path="/b/:buildId/tree"
              element={<TreePage create={recordingFactory().create} />}
            />
          </Routes>
        </MemoryRouter>
      </BuildStoreProvider>,
    );

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("Couldn't load the ascendancies");
    expect(alert).toHaveTextContent("The calculation engine crashed and was restarted.");
    expect(screen.queryByRole("combobox", { name: "Ascendancy" })).toBeNull();
    expect(reportError).not.toHaveBeenCalled();
  });
});

describe("TreeScreen variant picker", () => {
  const WARBAND: TreeNode = {
    id: 7,
    position: { x: 7, y: 0 },
    kind: "notable",
    hasEffectArt: false,
    group: 1,
    name: "Lessons in War",
    ascendancy: null,
    art: { icon: null, overlay: null, effect: null },
    unlockConstraint: [],
    classes: [],
    variants: [
      { effectId: 19007, name: "Redblade", stats: ["Grants Skill: Forge of the Molten One"] },
      { effectId: 19993, name: "Mutewind", stats: ["Grants Skill: Tempest of the Snowy Peaks"] },
    ],
    variantRequirement: null,
    stats: [],
  };
  const MODEL = buildTreeModel([...TREE.nodes, WARBAND], []);
  const START = String(WITCH.startNode);
  const AT = { x: 40, y: 50 };

  const EDITED = '<PathOfBuilding2 edited="1"/>';

  async function openTree(
    variant: number | null,
    allocated: readonly number[] = [WITCH.startNode],
  ) {
    const edits: TreeChange[] = [];
    const asked: number[] = [];
    const calculated: string[] = [];
    const engine = fakeEngine({
      tree: () => Promise.resolve(MODEL),
      calculate: (input) => {
        calculated.push(input.text);
        return Promise.resolve(allocating(...allocated.map((node) => [node, null] as const)));
      },
      treeVariant: (_, node) => {
        asked.push(node);
        return Promise.resolve({ variant });
      },
      editXml: (_, changes) => {
        edits.push(...changes);
        return Promise.resolve({ xml: EDITED });
      },
    });
    const store = createBuildStore({ engine, newId: () => "i1" });
    const xml = `<PathOfBuilding2><Tree activeSpec="1"><Spec nodes="${START}"/></Tree></PathOfBuilding2>`;
    await store.getState().importBuild({ format: "xml", text: xml });
    const factory = recordingFactory();
    render(
      <BuildStoreProvider store={store}>
        <MemoryRouter initialEntries={["/b/i1/tree"]}>
          <Routes>
            <Route path="/b/:buildId/tree" element={<TreePage create={factory.create} />} />
          </Routes>
        </MemoryRouter>
      </BuildStoreProvider>,
    );
    await screen.findByRole("application", { name: "Passive tree" });
    const deps = factory.calls.at(-1);
    if (deps === undefined) throw new Error("the renderer was never created");
    return { deps, edits, asked, calculated };
  }

  it("clicking an unallocated variant node asks for the variant, then sets it and allocates", async () => {
    const { deps, edits, calculated } = await openTree(null);

    act(() => {
      deps.onActivate?.(7);
    });

    const picker = await screen.findByRole("dialog", { name: "Lessons in War" });
    expect(within(picker).getByRole("radio", { name: /Redblade/ })).toBeChecked();
    expect(within(picker).getByRole("radio", { name: /Redblade/ })).toHaveFocus();
    expect(picker).toHaveTextContent("Grants Skill: Tempest of the Snowy Peaks");
    expect(edits).toEqual([]);
    fireEvent.click(within(picker).getByRole("radio", { name: /Mutewind/ }));
    fireEvent.click(within(picker).getByRole("button", { name: "Allocate" }));

    await vi.waitFor(() => {
      expect(calculated).toHaveLength(2);
    });
    expect(edits).toEqual([
      { kind: "setVariant", node: 7, effect: 19993 },
      { kind: "alloc", node: 7 },
    ]);
    expect(calculated[1]).toBe(EDITED);
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("clicking an unallocated variant node preselects the variant the engine reads for it", async () => {
    const { deps, asked } = await openTree(19993);

    act(() => {
      deps.onActivate?.(7);
    });

    const picker = await screen.findByRole("dialog", { name: "Lessons in War" });
    expect(within(picker).getByRole("radio", { name: /Mutewind/ })).toBeChecked();
    expect(asked).toEqual([7]);
  });

  it("right-clicking an allocated variant node reopens it on the current variant and only changes it", async () => {
    const { deps, edits } = await openTree(19993, [WITCH.startNode, 7]);
    act(() => {
      deps.onMenu?.({ node: 7, at: AT });
    });

    const picker = await screen.findByRole("dialog", { name: "Lessons in War" });
    expect(within(picker).getByRole("radio", { name: /Mutewind/ })).toBeChecked();
    fireEvent.click(within(picker).getByRole("radio", { name: /Redblade/ }));
    fireEvent.click(within(picker).getByRole("button", { name: "Choose" }));

    await vi.waitFor(() => {
      expect(edits).toEqual([{ kind: "setVariant", node: 7, effect: 19007 }]);
    });
  });

  it("an allocated variant node without a chosen variant selects none until one is picked", async () => {
    const { deps } = await openTree(null, [WITCH.startNode, 7]);
    act(() => {
      deps.onMenu?.({ node: 7, at: AT });
    });

    const picker = await screen.findByRole("dialog", { name: "Lessons in War" });
    expect(within(picker).queryByRole("radio", { checked: true })).toBeNull();
    expect(within(picker).getByRole("radio", { name: /Redblade/ })).toHaveFocus();
    expect(within(picker).getByRole("button", { name: "Choose" })).toHaveAttribute(
      "aria-disabled",
      "true",
    );
  });

  it("Esc and Cancel close the picker without editing", async () => {
    const { deps, edits } = await openTree(null);
    act(() => {
      deps.onActivate?.(7);
    });

    fireEvent.keyDown(await screen.findByRole("dialog"), { key: "Escape" });
    expect(screen.queryByRole("dialog")).toBeNull();
    act(() => {
      deps.onActivate?.(7);
    });
    fireEvent.click(await screen.findByRole("button", { name: "Cancel" }));

    expect(screen.queryByRole("dialog")).toBeNull();
    expect(edits).toEqual([]);
  });

  it("right-clicking a node without variants opens nothing", async () => {
    const { deps, asked } = await openTree(null);

    act(() => {
      deps.onMenu?.({ node: WITCH.startNode, at: AT });
    });

    expect(screen.queryByRole("dialog")).toBeNull();
    expect(asked).toEqual([]);
  });
});
