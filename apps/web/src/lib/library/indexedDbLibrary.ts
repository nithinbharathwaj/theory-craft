import {
  type BuildLibrary,
  type SavedBuild,
  createMemoryLibrary,
  parseSavedBuild,
} from "./savedBuild.ts";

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
  const db = await Promise.race([settled(request), blocked]);
  db.onversionchange = () => {
    db.close();
  };
  return db;
}

function indexedDbLibrary(db: IDBDatabase): BuildLibrary {
  return {
    get: async (id) => {
      const value: unknown = await settled(
        db.transaction(BUILDS, "readonly").objectStore(BUILDS).get(id),
      );
      return parseSavedBuild(value);
    },
    put: (build: SavedBuild) => {
      const transaction = db.transaction(BUILDS, "readwrite");
      transaction.objectStore(BUILDS).put(build);
      return committed(transaction);
    },
  };
}

async function openLibrary(factory: IDBFactory | undefined): Promise<BuildLibrary> {
  if (factory === undefined) return createMemoryLibrary();
  try {
    return indexedDbLibrary(await openDatabase(factory));
  } catch {
    return createMemoryLibrary();
  }
}

export function createBrowserLibrary(factory: IDBFactory | undefined): BuildLibrary {
  const opening = openLibrary(factory);
  return {
    get: async (id) => (await opening).get(id),
    put: async (build) => {
      await (await opening).put(build);
    },
  };
}
