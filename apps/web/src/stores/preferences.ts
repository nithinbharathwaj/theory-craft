import { z } from "zod";
import { type StoreApi, createStore } from "zustand";

export const PREFERENCES_KEY = "theory-craft.preferences";

export const MEDIA = {
  reduceMotion: "(prefers-reduced-motion: reduce)",
  reduceTransparency: "(prefers-reduced-transparency: reduce)",
  finePointer: "(hover: hover) and (pointer: fine)",
} as const;

type MediaQueryText = (typeof MEDIA)[keyof typeof MEDIA];

const PreferenceSchema = z.union([z.literal("system"), z.boolean()]).catch("system");

const PreferencesSchema = z.object({
  reduceMotion: PreferenceSchema,
  reduceTransparency: PreferenceSchema,
  tiltCards: PreferenceSchema,
  gameArt: PreferenceSchema,
  singleKeyShortcuts: PreferenceSchema,
});

export type Preference = z.infer<typeof PreferenceSchema>;
export type Preferences = z.infer<typeof PreferencesSchema>;
export type PreferenceKey = keyof Preferences;

export interface ResolvedPreferences {
  readonly motion: "full" | "reduce";
  readonly glass: "on" | "off";
  readonly tilt: "on" | "off";
}

export interface PreferencesState extends Preferences {
  readonly setPreference: (key: PreferenceKey, value: Preference) => void;
}

export interface MediaQuery {
  readonly matches: boolean;
  addEventListener(type: "change", listener: () => void): void;
  removeEventListener(type: "change", listener: () => void): void;
}

export interface StorageLike {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
}

export interface PreferencesDeps {
  readonly storage: () => StorageLike;
  readonly matchMedia: (query: MediaQueryText) => MediaQuery;
  readonly root: HTMLElement;
}

export const SYSTEM_PREFERENCES: Preferences = {
  reduceMotion: "system",
  reduceTransparency: "system",
  tiltCards: "system",
  gameArt: "system",
  singleKeyShortcuts: "system",
};

export function resolvePreferences(
  preferences: Preferences,
  matches: (query: MediaQueryText) => boolean,
): ResolvedPreferences {
  const choose = (value: Preference, query: MediaQueryText) =>
    typeof value === "boolean" ? value : matches(query);
  return {
    motion: choose(preferences.reduceMotion, MEDIA.reduceMotion) ? "reduce" : "full",
    glass: choose(preferences.reduceTransparency, MEDIA.reduceTransparency) ? "off" : "on",
    tilt: preferences.tiltCards !== false && matches(MEDIA.finePointer) ? "on" : "off",
  };
}

export interface PreferencesHandle {
  readonly store: StoreApi<PreferencesState>;
  readonly dispose: () => void;
}

function guarded(storage: () => StorageLike): StorageLike {
  const unsaved = new Map<string, string>();
  return {
    getItem: (key) => {
      const kept = unsaved.get(key);
      if (kept !== undefined) return kept;
      try {
        return storage().getItem(key);
      } catch {
        return null;
      }
    },
    setItem: (key, value) => {
      try {
        storage().setItem(key, value);
        unsaved.delete(key);
      } catch {
        unsaved.set(key, value);
      }
    },
  };
}

function readStored(storage: StorageLike): Preferences {
  const raw = storage.getItem(PREFERENCES_KEY);
  if (raw === null) return SYSTEM_PREFERENCES;
  try {
    return PreferencesSchema.catch(SYSTEM_PREFERENCES).parse(JSON.parse(raw));
  } catch (err: unknown) {
    if (err instanceof SyntaxError) return SYSTEM_PREFERENCES;
    throw err;
  }
}

export function createPreferencesStore({
  storage: openStorage,
  matchMedia,
  root,
}: PreferencesDeps): PreferencesHandle {
  const storage = guarded(openStorage);
  const queries = new Map(Object.values(MEDIA).map((query) => [query, matchMedia(query)]));
  const matches = (query: MediaQueryText) => queries.get(query)?.matches ?? false;
  const store = createStore<PreferencesState>()((set, get) => ({
    ...readStored(storage),
    setPreference: (key, value) => {
      const { reduceMotion, reduceTransparency, tiltCards, gameArt, singleKeyShortcuts } = get();
      const next: Preferences = {
        reduceMotion,
        reduceTransparency,
        tiltCards,
        gameArt,
        singleKeyShortcuts,
        [key]: value,
      };
      set(next);
      storage.setItem(PREFERENCES_KEY, JSON.stringify(next));
    },
  }));
  const apply = () => {
    const resolved = resolvePreferences(store.getState(), matches);
    root.dataset.motion = resolved.motion;
    root.dataset.glass = resolved.glass;
    root.dataset.tilt = resolved.tilt;
  };
  apply();
  const unsubscribe = store.subscribe(apply);
  for (const query of queries.values()) query.addEventListener("change", apply);
  return {
    store,
    dispose: () => {
      unsubscribe();
      for (const query of queries.values()) query.removeEventListener("change", apply);
    },
  };
}
