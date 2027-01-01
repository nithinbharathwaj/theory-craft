import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { BrowserRouter } from "react-router";

import { App } from "./app/App.tsx";
import { spawnBrowserWorker } from "./engine/browserWorker.ts";
import { createEngineClient } from "./engine/client.ts";
import { createBrowserLibrary } from "./lib/library/indexedDbLibrary.ts";
import { registerServiceWorker } from "./lib/pwa/registerServiceWorker.ts";
import { BuildStoreProvider, createBuildStore } from "./stores/build.tsx";
import { LibraryStoreProvider, createLibraryStore } from "./stores/library.tsx";
import { PreferencesStoreProvider } from "./stores/preferencesContext.tsx";
import { createPreferencesStore } from "./stores/preferences.ts";
import { ArtStoreProvider, createArtStore } from "./ui/art/artStore.tsx";
import { toast } from "./ui/toast/toastStore.ts";
import "./styles/tokens.css";
import "./styles/fonts.css";
import "./styles/base.css";

const root = document.getElementById("root");
if (root === null) throw new Error("index.html has no #root element");

const preferences = createPreferencesStore({
  storage: () => localStorage,
  matchMedia: (query) => window.matchMedia(query),
  root: document.documentElement,
});

function saveDataOn(): boolean {
  const connection: unknown = Reflect.get(navigator, "connection");
  const saveData =
    typeof connection === "object" &&
    connection !== null &&
    "saveData" in connection &&
    connection.saveData === true;
  return saveData || window.matchMedia("(prefers-reduced-data: reduce)").matches;
}

async function fetchJson(url: URL): Promise<unknown> {
  const response = await fetch(url, { signal: AbortSignal.timeout(10_000) });
  if (!response.ok) throw new Error(`${url.href} answered ${String(response.status)}`);
  const body: unknown = await response.json();
  return body;
}

const art = createArtStore({
  directory: __CLASS_ART_DIR__,
  fetchJson,
  saveData: saveDataOn(),
});
const syncGameArt = () => {
  art.getState().setEnabled(preferences.store.getState().gameArt !== false);
};
syncGameArt();
preferences.store.subscribe(syncGameArt);
void art.getState().load();

const library = createBrowserLibrary(globalThis.indexedDB, () => {
  toast({
    tone: "warning",
    title: "Reload this tab to keep saving builds",
    body: "theory-craft was updated in another tab, so this tab can no longer save to the library.",
  });
  void libraryStore.getState().refresh();
});
const store = createBuildStore({
  engine: createEngineClient({ spawn: spawnBrowserWorker }),
  library,
});
const libraryStore = createLibraryStore({ library });
void libraryStore.getState().refresh();

function registerOfflineSupport(): void {
  if (!import.meta.env.PROD || !("serviceWorker" in navigator)) return;
  registerServiceWorker({
    container: navigator.serviceWorker,
    base: import.meta.env.BASE_URL,
    onUpdateReady: (apply) => {
      toast({
        tone: "info",
        title: "A new version is ready.",
        action: { label: "Reload", onAction: apply },
      });
    },
    reload: () => {
      window.location.reload();
    },
  }).catch(reportError);
}

void store.getState().startEngine().catch(reportError).finally(registerOfflineSupport);

createRoot(root).render(
  <StrictMode>
    <BrowserRouter basename={import.meta.env.BASE_URL}>
      <BuildStoreProvider store={store}>
        <LibraryStoreProvider store={libraryStore}>
          <ArtStoreProvider store={art}>
            <PreferencesStoreProvider store={preferences.store}>
              <App />
            </PreferencesStoreProvider>
          </ArtStoreProvider>
        </LibraryStoreProvider>
      </BuildStoreProvider>
    </BrowserRouter>
  </StrictMode>,
);
