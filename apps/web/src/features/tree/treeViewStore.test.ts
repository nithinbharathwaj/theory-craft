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
