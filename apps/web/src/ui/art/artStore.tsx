import { type ReactNode, createContext, useContext } from "react";
import { type StoreApi, createStore, useStore } from "zustand";

import { dataUrl } from "../../engine/dataUrl.ts";
import {
  ArtManifestSchema,
  type ClassArt,
  artDirectory,
  createClassArt,
  manifestPath,
} from "./manifest.ts";

export interface ArtState {
  readonly loaded: ClassArt | undefined;
  readonly enabled: boolean;
  readonly saveData: boolean;
  readonly failed: ReadonlySet<string>;
  readonly load: (pobCommit: string) => Promise<void>;
  readonly setEnabled: (enabled: boolean) => void;
  readonly markFailed: (src: string) => void;
}

export interface ArtStoreDeps {
  readonly built: readonly string[];
  readonly fetchJson: (url: URL) => Promise<unknown>;
  readonly saveData?: boolean;
  readonly base?: string;
}

export function createArtStore({
  built,
  fetchJson,
  saveData = false,
  base,
}: ArtStoreDeps): StoreApi<ArtState> {
  let requested: string | undefined;
  return createStore<ArtState>()((set) => ({
    loaded: undefined,
    enabled: true,
    saveData,
    failed: new Set(),
    load: async (pobCommit) => {
      const directory = artDirectory(pobCommit);
      if (requested === directory || !built.includes(directory)) return;
      requested = directory;
      let body: unknown;
      try {
        body = await fetchJson(dataUrl(manifestPath(pobCommit), base));
      } catch {
        return;
      }
      const parsed = ArtManifestSchema.safeParse(body);
      if (!parsed.success || `pob-${parsed.data.pob}` !== directory) return;
      if (requested === directory) set({ loaded: createClassArt(parsed.data, base) });
    },
    setEnabled: (enabled) => {
      set({ enabled });
    },
    markFailed: (src) => {
      set((state) => ({ failed: new Set(state.failed).add(src) }));
    },
  }));
}

const FALLBACK = createArtStore({
  built: [],
  fetchJson: () => Promise.reject(new Error("no class art")),
});

const ArtStoreContext = createContext<StoreApi<ArtState>>(FALLBACK);

export function ArtStoreProvider(props: {
  readonly store: StoreApi<ArtState>;
  readonly children: ReactNode;
}) {
  return <ArtStoreContext value={props.store}>{props.children}</ArtStoreContext>;
}

/** Select a value from the art store in context. */
export function useArtStore<T>(selector: (state: ArtState) => T): T {
  return useStore(useContext(ArtStoreContext), selector);
}

/** Return the loaded class art, or `undefined` while it is loading, missing or switched off. */
export function useClassArt(): ClassArt | undefined {
  return useArtStore((state) => (state.enabled ? state.loaded : undefined));
}
