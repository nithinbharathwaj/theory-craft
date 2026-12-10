import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { BrowserRouter } from "react-router";

import { App } from "./app/App.tsx";
import { spawnBrowserWorker } from "./engine/browserWorker.ts";
import { createEngineClient } from "./engine/client.ts";
import { BuildStoreProvider, createBuildStore } from "./stores/build.tsx";
import { createPreferencesStore } from "./stores/preferences.ts";
import "./styles/tokens.css";
import "./styles/fonts.css";
import "./styles/base.css";

const root = document.getElementById("root");
if (root === null) throw new Error("index.html has no #root element");

createPreferencesStore({
  storage: () => localStorage,
  matchMedia: (query) => window.matchMedia(query),
  root: document.documentElement,
});

const store = createBuildStore({ engine: createEngineClient({ spawn: spawnBrowserWorker }) });
store.getState().startEngine().catch(reportError);

createRoot(root).render(
  <StrictMode>
    <BrowserRouter basename={import.meta.env.BASE_URL}>
      <BuildStoreProvider store={store}>
        <App />
      </BuildStoreProvider>
    </BrowserRouter>
  </StrictMode>,
);
