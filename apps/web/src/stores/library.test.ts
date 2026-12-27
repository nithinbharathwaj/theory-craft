import { describe, expect, it } from "vitest";

import {
  type BuildLibrary,
  type SavedBuild,
  createMemoryLibrary,
} from "../lib/library/savedBuild.ts";
import { createLibraryStore } from "./library.tsx";

const IMPORTED: SavedBuild = {
  id: "i1",
  origin: "import",
  input: { format: "code", text: "eJw" },
  createdAt: 1,
  updatedAt: 10,
};

const NEW: SavedBuild = {
  id: "n1",
  origin: "new",
  name: "Fire witch",
  character: { className: "Witch", ascendancyName: null, level: 1 },
  input: { format: "xml", text: "<PathOfBuilding2/>" },
  createdAt: 2,
  updatedAt: 20,
};

async function libraryWith(...builds: SavedBuild[]): Promise<BuildLibrary> {
  const library = createMemoryLibrary();
  for (const build of builds) await library.put(build);
  return library;
}

describe("createLibraryStore", () => {
  it("starts loading, then lists the saved builds newest edit first with the storage kind", async () => {
    const store = createLibraryStore({ library: await libraryWith(IMPORTED, NEW) });
    expect(store.getState()).toMatchObject({ builds: undefined, storage: undefined });

    await store.getState().refresh();

    expect(store.getState()).toMatchObject({ builds: [NEW, IMPORTED], storage: "session" });
  });

  it("refresh treats an unreadable library as session storage with no builds", async () => {
    const library: BuildLibrary = {
      ...createMemoryLibrary(),
      list: () => Promise.reject(new DOMException("gone", "InvalidStateError")),
    };
    const store = createLibraryStore({ library });

    await store.getState().refresh();

    expect(store.getState()).toMatchObject({ builds: [], storage: "session" });
  });

  it("duplicate saves a new build as a named copy under a new id and time", async () => {
    const library = await libraryWith(NEW);
    const store = createLibraryStore({ library, newId: () => "n2", now: () => 99 });

    const copy = await store.getState().duplicate(NEW);

    const expected: SavedBuild = {
      ...NEW,
      id: "n2",
      name: "Fire witch (copy)",
      createdAt: 99,
      updatedAt: 99,
    };
    expect(copy).toEqual(expected);
    expect(await library.get("n1")).toEqual(NEW);
    expect(store.getState().builds).toEqual([expected, NEW]);
  });

  it("duplicate copies an imported build without a name", async () => {
    const store = createLibraryStore({
      library: await libraryWith(IMPORTED),
      newId: () => "i2",
      now: () => 50,
    });

    await expect(store.getState().duplicate(IMPORTED)).resolves.toEqual({
      ...IMPORTED,
      id: "i2",
      createdAt: 50,
      updatedAt: 50,
    });
  });

  it("remove deletes the build from the library and the list", async () => {
    const library = await libraryWith(IMPORTED, NEW);
    const store = createLibraryStore({ library });
    await store.getState().refresh();

    await store.getState().remove("n1");

    expect(await library.get("n1")).toBeUndefined();
    expect(store.getState().builds).toEqual([IMPORTED]);
  });

  it("remove keeps the list when the library fails to delete", async () => {
    const failure = new DOMException("quota", "QuotaExceededError");
    const library: BuildLibrary = {
      ...(await libraryWith(NEW)),
      delete: () => Promise.reject(failure),
    };
    const store = createLibraryStore({ library });
    await store.getState().refresh();

    await expect(store.getState().remove("n1")).rejects.toBe(failure);
    expect(store.getState().builds).toEqual([NEW]);
  });
});
