import { type StoreApi, createStore } from "zustand";

export interface TreeViewState {
  readonly allocated: ReadonlySet<number>;
  readonly setAllocated: (allocated: ReadonlySet<number>) => void;
}

export type TreeViewStore = StoreApi<TreeViewState>;

export function createTreeViewStore(allocated: ReadonlySet<number> = new Set()): TreeViewStore {
  return createStore<TreeViewState>()((set) => ({
    allocated,
    setAllocated: (next) => {
      set({ allocated: next });
    },
  }));
}
