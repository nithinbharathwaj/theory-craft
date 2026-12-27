import { type StoreApi, createStore } from "zustand";

export type TreePreview =
  | { readonly kind: "none" }
  | { readonly kind: "path"; readonly nodes: ReadonlySet<number> }
  | { readonly kind: "removal"; readonly nodes: ReadonlySet<number> };

export const NO_PREVIEW: TreePreview = { kind: "none" };

export interface TreeViewState {
  readonly allocated: ReadonlySet<number>;
  readonly preview: TreePreview;
  readonly setAllocated: (allocated: ReadonlySet<number>) => void;
  readonly setPreview: (preview: TreePreview) => void;
}

export type TreeViewStore = StoreApi<TreeViewState>;

export function createTreeViewStore(allocated: ReadonlySet<number> = new Set()): TreeViewStore {
  return createStore<TreeViewState>()((set) => ({
    allocated,
    preview: NO_PREVIEW,
    setAllocated: (next) => {
      set({ allocated: next });
    },
    setPreview: (preview) => {
      set({ preview });
    },
  }));
}
