import { type BuildLibrary, createMemoryLibrary, parseSavedBuild } from "./savedBuild.ts";

const DATABASE = "theory-craft";
const VERSION = 1;
const BUILDS = "builds";

function failure(error: DOMException | null, what: string): Error {
  return error ?? new Error(`IndexedDB ${what} failed`);
}

function settled<T>(request: IDBRequest<T>): Promise<T> {
  return new Promise((resolve, reject) => {
    request.onsuccess = () => {
      resolve(request.result);
    };
    request.onerror = () => {
      reject(failure(request.error, "request"));
    };
  });
}

function committed(transaction: IDBTransaction): Promise<void> {
  return new Promise((resolve, reject) => {
    transaction.oncomplete = () => {
      resolve();
    };
    transaction.onerror = () => {
      reject(failure(transaction.error, "transaction"));
    };
    transaction.onabort = () => {
      reject(failure(transaction.error, "transaction"));
    };
  });
}

async function openDatabase(factory: IDBFactory): Promise<IDBDatabase> {
  const request = factory.open(DATABASE, VERSION);
  request.onupgradeneeded = () => {
    request.result.createObjectStore(BUILDS, { keyPath: "id" });
  };
  const blocked = new Promise<never>((_, reject) => {
    request.onblocked = () => {
      request.onsuccess = () => {
        request.result.close();
      };
      reject(new Error("IndexedDB open is blocked by another tab"));
    };
  });
  return Promise.race([settled(request), blocked]);
}

export interface VersionedDatabase {
  addEventListener(type: "versionchange", listener: () => void): void;
  close(): void;
}

export function closeOnVersionChange(
  db: VersionedDatabase,
  library: BuildLibrary,
  onClosed: () => void,
): BuildLibrary {
  let current = library;
  db.addEventListener("versionchange", () => {
    db.close();
    current = createMemoryLibrary();
    onClosed();
  });
  return {
    storage: () => current.storage(),
    list: () => current.list(),
    get: (id) => current.get(id),
    put: (build) => current.put(build),
    delete: (id) => current.delete(id),
  };
}

function write(db: IDBDatabase, change: (store: IDBObjectStore) => void): Promise<void> {
  const transaction = db.transaction(BUILDS, "readwrite");
  change(transaction.objectStore(BUILDS));
  return committed(transaction);
}

function indexedDbLibrary(db: IDBDatabase): BuildLibrary {
  const read = () => db.transaction(BUILDS, "readonly").objectStore(BUILDS);
  return {
    storage: () => Promise.resolve("persistent"),
    list: async () => {
      const values: readonly unknown[] = await settled(read().getAll());
      return values.map(parseSavedBuild).filter((build) => build !== undefined);
    },
    get: async (id) => {
      const value: unknown = await settled(read().get(id));
      return parseSavedBuild(value);
    },
    put: (build) =>
      write(db, (store) => {
        store.put(build);
      }),
    delete: (id) =>
      write(db, (store) => {
        store.delete(id);
      }),
  };
}

async function openLibrary(
  factory: IDBFactory | undefined,
  onClosed: () => void,
): Promise<BuildLibrary> {
  if (factory === undefined) return createMemoryLibrary();
  try {
    const db = await openDatabase(factory);
    return closeOnVersionChange(db, indexedDbLibrary(db), onClosed);
  } catch {
    return createMemoryLibrary();
  }
}

export function createBrowserLibrary(
  factory: IDBFactory | undefined,
  onClosed: () => void,
): BuildLibrary {
  const opening = openLibrary(factory, onClosed);
  return {
    storage: async () => (await opening).storage(),
    list: async () => (await opening).list(),
    get: async (id) => (await opening).get(id),
    put: async (build) => {
      await (await opening).put(build);
    },
    delete: async (id) => {
      await (await opening).delete(id);
    },
  };
}
