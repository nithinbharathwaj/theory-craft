import { describe, expect, it } from "vitest";

import indexHtml from "../../index.html?raw";
import {
  MEDIA,
  type MediaQuery,
  PREFERENCES_KEY,
  type Preferences,
  type StorageLike,
  createPreferencesStore,
  resolvePreferences,
} from "./preferences.ts";

type Query = (typeof MEDIA)[keyof typeof MEDIA];

class FakeMedia implements MediaQuery {
  matches: boolean;
  readonly #listeners = new Set<() => void>();

  constructor(matches: boolean) {
    this.matches = matches;
  }

  addEventListener(_type: "change", listener: () => void): void {
    this.#listeners.add(listener);
  }

  removeEventListener(_type: "change", listener: () => void): void {
    this.#listeners.delete(listener);
  }

  change(matches: boolean): void {
    this.matches = matches;
    for (const listener of this.#listeners) listener();
  }
}

function memoryStorage(items: Map<string, string>): () => StorageLike {
  return () => ({
    getItem: (key) => items.get(key) ?? null,
    setItem: (key, value) => items.set(key, value),
  });
}

function setup(
  stored: string | null,
  media: Partial<Record<Query, boolean>> = {},
  storage?: () => StorageLike,
) {
  const items = new Map<string, string>();
  if (stored !== null) items.set(PREFERENCES_KEY, stored);
  const queries = new Map<Query, FakeMedia>(
    Object.values(MEDIA).map((query) => [query, new FakeMedia(media[query] ?? false)]),
  );
  const root = document.createElement("html");
  const { store, dispose } = createPreferencesStore({
    storage: storage ?? memoryStorage(items),
    matchMedia: (query) => queries.get(query) ?? new FakeMedia(false),
    root,
  });
  return { store, dispose, root, items, queries };
}

const SYSTEM: Preferences = {
  reduceMotion: "system",
  reduceTransparency: "system",
  tiltCards: "system",
  gameArt: "system",
  singleKeyShortcuts: "system",
};

describe("resolvePreferences", () => {
  it.each([
    [
      "system follows the media queries",
      SYSTEM,
      true,
      { motion: "reduce", glass: "off", tilt: "on" },
    ],
    [
      "a stored choice wins over the media queries",
      {
        reduceMotion: false,
        reduceTransparency: false,
        tiltCards: false,
        gameArt: false,
        singleKeyShortcuts: false,
      },
      true,
      { motion: "full", glass: "on", tilt: "off" },
    ],
    [
      "tilt stays off on a coarse pointer even when chosen",
      {
        reduceMotion: true,
        reduceTransparency: true,
        tiltCards: true,
        gameArt: true,
        singleKeyShortcuts: true,
      },
      false,
      { motion: "reduce", glass: "off", tilt: "off" },
    ],
  ] as const)("%s", (_name, preferences, matches, expected) => {
    expect(resolvePreferences(preferences, () => matches)).toEqual(expected);
  });
});

describe("createPreferencesStore", () => {
  it("applies the stored choices to the root before any change", () => {
    const { store, root } = setup(
      JSON.stringify({ reduceMotion: true, reduceTransparency: "system", tiltCards: false }),
      { [MEDIA.finePointer]: true },
    );

    expect(store.getState()).toMatchObject({ reduceMotion: true, tiltCards: false });
    expect(root.dataset).toMatchObject({ motion: "reduce", glass: "on", tilt: "off" });
  });

  it.each([
    ["is not JSON", "{"],
    ["has values of the wrong type", JSON.stringify({ reduceMotion: "yes", tiltCards: 1 })],
    ["is not an object", "null"],
  ])("falls back to system when the stored value %s", (_name, stored) => {
    const { store } = setup(stored);

    expect(store.getState()).toMatchObject(SYSTEM);
  });

  it("setPreference persists the choice and updates the root", () => {
    const { store, root, items } = setup(null);

    store.getState().setPreference("reduceTransparency", true);

    expect(root.dataset.glass).toBe("off");
    expect(JSON.parse(items.get(PREFERENCES_KEY) ?? "")).toEqual({
      ...SYSTEM,
      reduceTransparency: true,
    });
  });

  it("follows a media query change while on system", () => {
    const { root, queries } = setup(null);

    queries.get(MEDIA.reduceMotion)?.change(true);

    expect(root.dataset.motion).toBe("reduce");
  });

  it("ignores a media query change once the user has chosen", () => {
    const { store, root, queries } = setup(null);
    store.getState().setPreference("reduceMotion", false);

    queries.get(MEDIA.reduceMotion)?.change(true);

    expect(root.dataset.motion).toBe("full");
  });

  it("keeps full motion when the user chose it while the system asks for reduced motion", () => {
    const { root } = setup(JSON.stringify({ reduceMotion: false }), {
      [MEDIA.reduceMotion]: true,
    });

    expect(root.dataset.motion).toBe("full");
  });

  it.each([
    [
      "storage itself cannot be opened",
      () => {
        throw new DOMException("blocked", "SecurityError");
      },
    ],
    [
      "every read and write throws",
      () => ({
        getItem: () => {
          throw new DOMException("blocked", "SecurityError");
        },
        setItem: () => {
          throw new DOMException("full", "QuotaExceededError");
        },
      }),
    ],
  ])("falls back to system and keeps choices in memory when %s", (_name, storage) => {
    const { store, root } = setup(null, { [MEDIA.reduceMotion]: true }, storage);
    expect(store.getState()).toMatchObject(SYSTEM);
    expect(root.dataset.motion).toBe("reduce");

    store.getState().setPreference("reduceMotion", false);

    expect(store.getState().reduceMotion).toBe(false);
    expect(root.dataset.motion).toBe("full");
  });

  it("stops following the media queries once disposed", () => {
    const { root, queries, dispose } = setup(null);
    dispose();

    queries.get(MEDIA.reduceMotion)?.change(true);

    expect(root.dataset.motion).toBe("full");
  });

  it("turns tilt off when the pointer becomes coarse", () => {
    const { root, queries } = setup(null, { [MEDIA.finePointer]: true });
    expect(root.dataset.tilt).toBe("on");

    queries.get(MEDIA.finePointer)?.change(false);

    expect(root.dataset.tilt).toBe("off");
  });
});

describe("index.html", () => {
  it("reads the same storage key and queries before first paint", () => {
    expect(indexHtml).toContain(`localStorage.getItem("${PREFERENCES_KEY}")`);
    for (const query of Object.values(MEDIA)) expect(indexHtml).toContain(`"${query}"`);
  });
});
