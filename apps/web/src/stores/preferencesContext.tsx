import { type ReactNode, createContext, useContext } from "react";
import { type StoreApi, createStore, useStore } from "zustand";

import { type PreferencesState, SYSTEM_PREFERENCES } from "./preferences.ts";

const FALLBACK = createStore<PreferencesState>()((set) => ({
  ...SYSTEM_PREFERENCES,
  setPreference: (key, value) => {
    set({ [key]: value });
  },
}));

const PreferencesStoreContext = createContext<StoreApi<PreferencesState>>(FALLBACK);

export function PreferencesStoreProvider(props: {
  readonly store: StoreApi<PreferencesState>;
  readonly children: ReactNode;
}) {
  return <PreferencesStoreContext value={props.store}>{props.children}</PreferencesStoreContext>;
}

export function usePreferencesStore<T>(selector: (state: PreferencesState) => T): T {
  return useStore(useContext(PreferencesStoreContext), selector);
}

export function useSingleKeyShortcuts(): boolean {
  return usePreferencesStore((s) => s.singleKeyShortcuts !== false);
}
