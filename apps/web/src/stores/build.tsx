import { type ReactNode, createContext, useContext } from "react";
import { type StoreApi, createStore, useStore } from "zustand";

import type { EngineClient } from "../engine/Engine.ts";
import { EngineError } from "../engine/EngineError.ts";
import type { BuildText, CalcResult, EngineInfo } from "../engine/contract.ts";

export type EngineStatus = "starting" | "ready" | "calculating" | "unavailable";

export interface LoadedBuild {
  readonly id: string;
  readonly input: BuildText;
  readonly result: CalcResult;
}

export interface BuildState {
  readonly engineStatus: EngineStatus;
  readonly engineInfo: EngineInfo | undefined;
  readonly restarts: number;
  readonly build: LoadedBuild | undefined;
  readonly startEngine: () => Promise<void>;
  readonly importBuild: (input: BuildText) => Promise<LoadedBuild>;
}

export interface BuildStoreDeps {
  readonly engine: EngineClient;
  readonly newId?: () => string;
}

export function createBuildStore({
  engine,
  newId = () => crypto.randomUUID().slice(0, 8),
}: BuildStoreDeps): StoreApi<BuildState> {
  return createStore<BuildState>()((set) => ({
    engineStatus: "starting",
    engineInfo: undefined,
    restarts: 0,
    build: undefined,
    startEngine: async () => {
      try {
        const engineInfo = await engine.load();
        set({ engineStatus: "ready", engineInfo, restarts: engine.restarts });
      } catch (err: unknown) {
        set({ engineStatus: "unavailable", restarts: engine.restarts });
        if (!(err instanceof EngineError)) throw err;
      }
    },
    importBuild: async (input) => {
      set({ engineStatus: "calculating" });
      try {
        const result = await engine.calculate(input);
        const build: LoadedBuild = { id: newId(), input, result };
        set({ build, engineStatus: "ready", restarts: engine.restarts });
        return build;
      } catch (err: unknown) {
        set({ engineStatus: "ready", restarts: engine.restarts });
        throw err;
      }
    },
  }));
}

const BuildStoreContext = createContext<StoreApi<BuildState> | undefined>(undefined);

export function BuildStoreProvider(props: {
  readonly store: StoreApi<BuildState>;
  readonly children: ReactNode;
}) {
  return <BuildStoreContext value={props.store}>{props.children}</BuildStoreContext>;
}

export function useBuildStore<T>(selector: (state: BuildState) => T): T {
  const store = useContext(BuildStoreContext);
  if (store === undefined) throw new Error("useBuildStore needs a BuildStoreProvider");
  return useStore(store, selector);
}
