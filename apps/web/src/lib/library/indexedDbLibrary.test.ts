import { describe, expect, it } from "vitest";

import { closeOnVersionChange } from "./indexedDbLibrary.ts";
import { type BuildLibrary, type SavedBuild, createMemoryLibrary } from "./savedBuild.ts";

const BUILD: SavedBuild = {
  id: "b1",
  origin: "import",
  input: { format: "code", text: "eJw" },
  createdAt: 1,
  updatedAt: 1,
};

class FakeDatabase extends EventTarget {
  closes = 0;

  close(): void {
    this.closes++;
  }
}

function refusingLibrary(): BuildLibrary {
  const closed = () => Promise.reject(new DOMException("closed", "InvalidStateError"));
  return { storage: closed, list: closed, get: closed, put: closed, delete: closed };
}

describe("closeOnVersionChange", () => {
  it("uses the database library until a newer version is requested", async () => {
    const persistent = createMemoryLibrary();
    const db = new FakeDatabase();
    const library = closeOnVersionChange(db, persistent, () => undefined);

    await library.put(BUILD);

    expect(await persistent.get("b1")).toEqual(BUILD);
    expect(db.closes).toBe(0);
  });

  it("closes the database on versionchange, reports it once, and keeps saving for the session", async () => {
    const db = new FakeDatabase();
    let reports = 0;
    const library = closeOnVersionChange(db, refusingLibrary(), () => {
      reports++;
    });

    db.dispatchEvent(new Event("versionchange"));
    await library.put(BUILD);

    expect(db.closes).toBe(1);
    expect(reports).toBe(1);
    expect(await library.get("b1")).toEqual(BUILD);
    expect(await library.storage()).toBe("session");
    expect(await library.list()).toEqual([BUILD]);
  });
});
