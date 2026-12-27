import { type ReactNode, createContext, useContext } from "react";
import { type StoreApi, createStore, useStore } from "zustand";

import type { BuildLibrary, LibraryStorage, SavedBuild } from "../lib/library/savedBuild.ts";

export interface LibraryState {
  readonly builds: readonly SavedBuild[] | undefined;
  readonly storage: LibraryStorage | undefined;
  readonly refresh: () => Promise<void>;
  readonly duplicate: (build: SavedBuild) => Promise<SavedBuild>;
  readonly remove: (id: string) => Promise<void>;
}

export interface LibraryStoreDeps {
  readonly library: BuildLibrary;
  readonly newId?: () => string;
  readonly now?: () => number;
}

function newestFirst(builds: readonly SavedBuild[]): readonly SavedBuild[] {
  return builds.toSorted((a, b) => b.updatedAt - a.updatedAt);
}

export function createLibraryStore({
  library,
  newId = () => crypto.randomUUID(),
  now = Date.now,
}: LibraryStoreDeps): StoreApi<LibraryState> {
  return createStore<LibraryState>()((set, get) => {
    const refresh = async () => {
      try {
        const [storage, builds] = await Promise.all([library.storage(), library.list()]);
        set({ storage, builds: newestFirst(builds) });
      } catch {
        set({ storage: "session", builds: [] });
      }
    };
    return {
      builds: undefined,
      storage: undefined,
      refresh,
      duplicate: async (build) => {
        const time = now();
        const copy: SavedBuild =
          build.origin === "new"
            ? {
                ...build,
                id: newId(),
                name: `${build.name} (copy)`,
                createdAt: time,
                updatedAt: time,
              }
            : { ...build, id: newId(), createdAt: time, updatedAt: time };
        await library.put(copy);
        await refresh();
        return copy;
      },
      remove: async (id) => {
        await library.delete(id);
        set({ builds: get().builds?.filter((build) => build.id !== id) });
      },
    };
  });
}

const LibraryStoreContext = createContext<StoreApi<LibraryState> | undefined>(undefined);

export function LibraryStoreProvider(props: {
  readonly store: StoreApi<LibraryState>;
  readonly children: ReactNode;
}) {
  return <LibraryStoreContext value={props.store}>{props.children}</LibraryStoreContext>;
}

export function useLibraryStore<T>(selector: (state: LibraryState) => T): T {
  const store = useContext(LibraryStoreContext);
  if (store === undefined) throw new Error("useLibraryStore needs a LibraryStoreProvider");
  return useStore(store, selector);
}
