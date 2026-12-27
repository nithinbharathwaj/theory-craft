import { describe, expect, it, vi } from "vitest";

import { createTreeViewStore } from "./treeViewStore.ts";

describe("createTreeViewStore", () => {
  it("notifies subscribers with the new allocation", () => {
    const store = createTreeViewStore(new Set([1]));
    const listener = vi.fn();
    store.subscribe(listener);
    const next = new Set([1, 2]);

    store.getState().setAllocated(next);

    expect(store.getState().allocated).toBe(next);
    expect(listener).toHaveBeenCalledOnce();
  });
});

describe("createTreeViewStore preview", () => {
  it("starts with no preview and notifies subscribers of a new one", () => {
    const store = createTreeViewStore();
    const listener = vi.fn();
    store.subscribe(listener);
    const preview = { kind: "path", nodes: new Set([3]) } as const;

    expect(store.getState().preview).toEqual({ kind: "none" });
    store.getState().setPreview(preview);

    expect(store.getState().preview).toBe(preview);
    expect(listener).toHaveBeenCalledOnce();
  });
});

describe("createTreeViewStore search", () => {
  it("stores the matches and a fresh focus request each time, even for the same node", () => {
    const store = createTreeViewStore();
    const matches = new Set([4, 7]);

    store.getState().setMatches(matches);
    store.getState().focusOn(7);
    const first = store.getState().focus;
    store.getState().focusOn(7);

    expect(store.getState().matches).toBe(matches);
    expect(store.getState().focus).toEqual({ node: 7 });
    expect(store.getState().focus).not.toBe(first);
  });
});
