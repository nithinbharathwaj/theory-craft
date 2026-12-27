import { act, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { buildTreeModel } from "./render/model.ts";
import type { TreeControllerDeps } from "./render/TreeController.ts";
import {
  RESTORE_TIMEOUT_MS,
  TreeCanvas,
  type CreateTreeRenderer,
  type TreeRenderer,
} from "./TreeCanvas.tsx";
import { createTreeViewStore } from "./treeViewStore.ts";

const model = buildTreeModel(
  [
    {
      id: 1,
      position: { x: 0, y: 0 },
      kind: "small",
      hasEffectArt: false,
      group: 1,
      name: "Node",
      ascendancy: null,
      art: { icon: null, overlay: null, effect: null },
      unlockConstraint: [],
      classes: [],
      variants: [],
      variantRequirement: null,
      stats: [],
    },
  ],
  [],
);

interface Fake {
  readonly create: CreateTreeRenderer;
  readonly calls: TreeControllerDeps[];
  readonly renderers: { destroy: ReturnType<typeof vi.fn> }[];
}

function fakeFactory(outcomes: readonly ("ok" | "fail")[] = []): Fake {
  const calls: TreeControllerDeps[] = [];
  const renderers: { destroy: ReturnType<typeof vi.fn> }[] = [];
  const create: CreateTreeRenderer = (deps) => {
    const outcome = outcomes[calls.length] ?? "ok";
    calls.push(deps);
    if (outcome === "fail") return Promise.reject(new Error("context unavailable"));
    const renderer = { destroy: vi.fn() };
    renderers.push(renderer);
    const created: TreeRenderer = renderer;
    return Promise.resolve(created);
  };
  return { create, calls, renderers };
}

function lastCall(fake: Fake): TreeControllerDeps {
  const deps = fake.calls.at(-1);
  if (deps === undefined) throw new Error("the renderer was never created");
  return deps;
}

describe("TreeCanvas", () => {
  it("says why when the browser has no WebGL 2", async () => {
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(null);

    render(<TreeCanvas model={model} store={createTreeViewStore()} />);

    expect(await screen.findByRole("status")).toHaveTextContent(
      "This browser can't draw the passive tree because WebGL 2 is unavailable.",
    );
    expect(screen.queryByRole("application", { name: "Passive tree" })).not.toBeInTheDocument();
  });

  it("shows the restoring overlay on context loss and rebuilds from the same model on restore", async () => {
    const fake = fakeFactory();
    const store = createTreeViewStore();
    render(<TreeCanvas model={model} store={store} create={fake.create} />);
    await act(() => Promise.resolve());

    act(() => {
      lastCall(fake).onContextLost();
    });

    expect(screen.getByRole("status")).toHaveTextContent("Restoring the tree…");
    expect(screen.getByRole("application", { name: "Passive tree" })).toBeInTheDocument();

    await act(async () => {
      lastCall(fake).onContextRestored();
      await Promise.resolve();
    });

    expect(fake.calls).toHaveLength(2);
    expect(lastCall(fake).model).toBe(model);
    expect(lastCall(fake).store).toBe(store);
    expect(fake.renderers[0]?.destroy).toHaveBeenCalledOnce();
    expect(fake.renderers[1]?.destroy).not.toHaveBeenCalled();
    expect(screen.queryByRole("status")).not.toBeInTheDocument();
  });

  it("gives up with the error state after three failed rebuilds", async () => {
    const fake = fakeFactory(["ok", "fail", "fail", "fail", "fail"]);
    render(<TreeCanvas model={model} store={createTreeViewStore()} create={fake.create} />);
    await act(() => Promise.resolve());

    act(() => {
      lastCall(fake).onContextLost();
      lastCall(fake).onContextRestored();
    });

    expect(await screen.findByText(/Something went wrong while drawing/)).toBeInTheDocument();
    expect(fake.calls).toHaveLength(5);
  });

  it("recovers when a rebuild succeeds within the attempts", async () => {
    const fake = fakeFactory(["ok", "fail", "ok"]);
    render(<TreeCanvas model={model} store={createTreeViewStore()} create={fake.create} />);
    await act(() => Promise.resolve());

    act(() => {
      lastCall(fake).onContextLost();
      lastCall(fake).onContextRestored();
    });

    await vi.waitFor(() => {
      expect(fake.calls).toHaveLength(3);
    });
    await act(() => Promise.resolve());
    expect(screen.queryByRole("status")).not.toBeInTheDocument();
    expect(screen.getByRole("application", { name: "Passive tree" })).toBeInTheDocument();
  });

  describe("when the context is never restored", () => {
    beforeEach(() => {
      vi.useFakeTimers();
    });

    afterEach(() => {
      vi.useRealTimers();
    });

    it("rebuilds after the timeout and ends in the error state once the attempts run out", async () => {
      const fake = fakeFactory(["ok", "fail", "fail", "fail"]);
      render(<TreeCanvas model={model} store={createTreeViewStore()} create={fake.create} />);
      await act(() => Promise.resolve());
      act(() => {
        lastCall(fake).onContextLost();
      });

      await act(() => vi.advanceTimersByTimeAsync(RESTORE_TIMEOUT_MS - 1));
      expect(fake.calls).toHaveLength(1);

      await act(() => vi.advanceTimersByTimeAsync(1));

      expect(fake.calls).toHaveLength(4);
      expect(screen.getByText(/Something went wrong while drawing/)).toBeInTheDocument();
    });

    it("cancels the timeout when the context is restored", async () => {
      const fake = fakeFactory();
      render(<TreeCanvas model={model} store={createTreeViewStore()} create={fake.create} />);
      await act(() => Promise.resolve());
      act(() => {
        lastCall(fake).onContextLost();
      });
      await act(async () => {
        lastCall(fake).onContextRestored();
        await Promise.resolve();
      });

      await act(() => vi.advanceTimersByTimeAsync(RESTORE_TIMEOUT_MS * 2));

      expect(fake.calls).toHaveLength(2);
    });

    it("cancels the timeout on unmount", async () => {
      const fake = fakeFactory();
      const { unmount } = render(
        <TreeCanvas model={model} store={createTreeViewStore()} create={fake.create} />,
      );
      await act(() => Promise.resolve());
      act(() => {
        lastCall(fake).onContextLost();
      });
      unmount();

      expect(vi.getTimerCount()).toBe(0);
    });
  });
});
