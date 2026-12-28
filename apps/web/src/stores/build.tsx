import { type ReactNode, createContext, useContext } from "react";
import { type StoreApi, createStore, useStore } from "zustand";

import type { EngineClient } from "../engine/Engine.ts";
import { EngineError } from "../engine/EngineError.ts";
import type {
  Breakdown,
  BuildText,
  CalcResult,
  ClassInfo,
  Comparison,
  ConfigSection,
  EngineInfo,
  NumericOutputKey,
  TreeChange,
  TreeEdit,
  TreeOps,
  TreePath,
  TreeSpec,
} from "../engine/contract.ts";
import {
  type NewCharacter,
  NewCharacterError,
  checkLevel,
  newBuildXml,
  resolveCharacter,
} from "../features/new-build/buildXml.ts";
import type { TreeModel } from "../features/tree/render/model.ts";
import { type KpiHistory, recordHistory } from "../features/stats/kpiHistory.ts";
import { replaceCharacter } from "../lib/library/characterXml.ts";
import { buildXml } from "../lib/library/exportCode.ts";
import {
  type BuildLibrary,
  type SavedBuild,
  createMemoryLibrary,
} from "../lib/library/savedBuild.ts";

export type EngineStatus = "starting" | "ready" | "calculating" | "unavailable";

interface BuildRecord {
  readonly id: string;
  readonly input: BuildText;
  readonly result: CalcResult;
  readonly createdAt: number;
}

export interface ImportedBuild extends BuildRecord {
  readonly origin: "import";
}

export interface BuildCharacter {
  readonly className: string;
  readonly ascendancyName: string | null;
  readonly level: number;
}

export interface NewBuild extends BuildRecord {
  readonly origin: "new";
  readonly name: string;
  readonly character: BuildCharacter;
}

export type LoadedBuild = ImportedBuild | NewBuild;

export type NewBuildRequest = NewCharacter & { readonly name: string };

export class BuildNotSavedError extends Error {
  override readonly name = "BuildNotSavedError";
  readonly buildId: string;

  constructor(buildId: string) {
    super(`build ${buildId} is not saved in the library`);
    this.buildId = buildId;
  }
}

export interface BuildState {
  readonly engineStatus: EngineStatus;
  readonly engineInfo: EngineInfo | undefined;
  readonly restarts: number;
  readonly build: LoadedBuild | undefined;
  readonly kpiHistory: ReadonlyMap<string, KpiHistory>;
  readonly startEngine: () => Promise<void>;
  readonly importBuild: (input: BuildText) => Promise<ImportedBuild | undefined>;
  readonly createBuild: (request: NewBuildRequest) => Promise<NewBuild | undefined>;
  readonly updateBuild: (id: string, request: NewBuildRequest) => Promise<NewBuild | undefined>;
  readonly openBuild: (id: string) => Promise<LoadedBuild | undefined>;
  readonly editBuild: (
    id: string,
    edit: (xml: string) => string | Promise<string>,
  ) => Promise<LoadedBuild | undefined>;
  readonly editTree: (id: string, ...edits: TreeChange[]) => Promise<LoadedBuild | undefined>;
  readonly previewTreeEdit: (id: string, edit: TreeEdit) => Promise<TreeOps>;
  readonly previewDiff: (id: string, ...edits: TreeChange[]) => Promise<Comparison>;
  readonly treePath: (id: string, node: number) => Promise<TreePath>;
  readonly treeSpec: (id: string) => Promise<TreeSpec>;
  readonly variantOf: (id: string, node: number) => Promise<number | null>;
  readonly setAscendancy: (
    id: string,
    ascendancy: string | null,
  ) => Promise<LoadedBuild | undefined>;
  readonly classes: () => Promise<readonly ClassInfo[]>;
  readonly configOptions: () => Promise<readonly ConfigSection[]>;
  /** The passive tree, loaded once per store; a failed load is not cached, so a later call retries. */
  readonly tree: () => Promise<TreeModel>;
  readonly explain: (build: LoadedBuild, stat: NumericOutputKey) => Promise<Breakdown>;
}

interface Prepared<B extends LoadedBuild> {
  readonly input: BuildText;
  readonly build: (result: CalcResult) => B;
}

export interface BuildStoreDeps {
  readonly engine: EngineClient;
  readonly library?: BuildLibrary;
  readonly reportError?: (error: unknown) => void;
  readonly newId?: () => string;
  readonly now?: () => number;
}

function toSaved(build: LoadedBuild, updatedAt: number): SavedBuild {
  const record = { id: build.id, input: build.input, createdAt: build.createdAt, updatedAt };
  return build.origin === "new"
    ? { ...record, origin: "new", name: build.name, character: build.character }
    : { ...record, origin: "import" };
}

function toLoaded(saved: SavedBuild, result: CalcResult): LoadedBuild {
  const record = { id: saved.id, input: saved.input, createdAt: saved.createdAt, result };
  return saved.origin === "new"
    ? { ...record, origin: "new", name: saved.name, character: saved.character }
    : { ...record, origin: "import" };
}

export function createBuildStore({
  engine,
  library = createMemoryLibrary(),
  reportError = (error) => {
    globalThis.reportError(error);
  },
  newId = () => crypto.randomUUID(),
  now = Date.now,
}: BuildStoreDeps): StoreApi<BuildState> {
  let latest = 0;
  let edits: Promise<unknown> = Promise.resolve();
  let tree: Promise<TreeModel> | undefined;
  const explained = new WeakMap<LoadedBuild, Map<NumericOutputKey, Promise<Breakdown>>>();
  const begin = (): (() => boolean) => {
    const request = ++latest;
    return () => request === latest;
  };

  return createStore<BuildState>()((set, get) => {
    async function calculate<B extends LoadedBuild>(
      prepare: (info: EngineInfo) => Promise<Prepared<B>>,
    ): Promise<B | undefined> {
      const isLatest = begin();
      set({ engineStatus: "calculating" });
      let engineInfo: EngineInfo | undefined;
      try {
        engineInfo = await engine.load();
        const prepared = await prepare(engineInfo);
        const result = await engine.calculate(prepared.input);
        if (!isLatest()) return undefined;
        const build = prepared.build(result);
        set((state) => ({
          build,
          engineInfo,
          engineStatus: "ready",
          restarts: engine.restarts,
          kpiHistory: recordHistory(state.kpiHistory, build.id, result.output),
        }));
        return build;
      } catch (err: unknown) {
        if (!isLatest()) {
          if (err instanceof EngineError) return undefined;
          throw err;
        }
        const engineAnswered = err instanceof EngineError || err instanceof NewCharacterError;
        set({
          engineStatus: engineInfo !== undefined && engineAnswered ? "ready" : "unavailable",
          restarts: engine.restarts,
          ...(engineInfo === undefined ? {} : { engineInfo }),
        });
        throw err;
      }
    }

    async function save<B extends LoadedBuild>(build: B | undefined): Promise<B | undefined> {
      if (build === undefined) return undefined;
      await library.put(toSaved(build, now())).catch(reportError);
      return build;
    }

    async function calculateNew(
      { name, ...character }: NewBuildRequest,
      kept: Pick<NewBuild, "id" | "createdAt">,
      base?: BuildText,
    ): Promise<NewBuild | undefined> {
      checkLevel(character.level);
      return calculate(async (info) => {
        const classes = await engine.classes();
        const resolved = resolveCharacter(character, classes);
        const fresh = newBuildXml(character, classes, info.treeVersion);
        const input: BuildText = {
          format: "xml",
          text: base === undefined ? fresh : replaceCharacter(await buildXml(base), fresh),
        };
        const identity: BuildCharacter = {
          className: resolved.class.name,
          ascendancyName: resolved.ascendancy?.name ?? null,
          level: resolved.level,
        };
        return {
          input,
          build: (result) => ({
            ...kept,
            origin: "new",
            name,
            input,
            result,
            character: identity,
          }),
        };
      });
    }

    function enqueue<T>(run: () => Promise<T>): Promise<T> {
      const next = edits.then(run, run);
      edits = next.catch(() => undefined);
      return next;
    }

    function openXml(id: string): Promise<string> {
      const current = get().build;
      if (current?.id !== id) return Promise.reject(new Error(`build ${id} is not open`));
      return buildXml(current.input);
    }

    async function edit(
      id: string,
      change: (xml: string) => string | Promise<string>,
      update: (build: LoadedBuild) => LoadedBuild = (build) => build,
    ) {
      const current = get().build;
      if (current?.id !== id) throw new Error(`build ${id} is not open`);
      const input: BuildText = { format: "xml", text: await change(await buildXml(current.input)) };
      return calculate(() =>
        Promise.resolve({ input, build: (result) => update({ ...current, input, result }) }),
      ).then(save);
    }

    const editXml = async (xml: string, edits: readonly TreeChange[]) =>
      (await engine.editXml(xml, edits)).xml;

    async function changeAscendancy(id: string, ascendancy: string | null) {
      const classes = await engine.classes();
      const name =
        classes.flatMap((c) => c.ascendancies).find((a) => a.internalId === ascendancy)?.name ??
        null;
      const rename = (build: LoadedBuild): LoadedBuild =>
        build.origin === "new"
          ? { ...build, character: { ...build.character, ascendancyName: name } }
          : build;
      return edit(id, (xml) => editXml(xml, [{ kind: "setAscendancy", ascendancy }]), rename);
    }

    const loadTree = (): Promise<TreeModel> => {
      tree ??= engine.tree().catch((err: unknown) => {
        tree = undefined;
        throw err;
      });
      return tree;
    };

    return {
      engineStatus: "starting",
      engineInfo: undefined,
      restarts: 0,
      build: undefined,
      kpiHistory: new Map(),
      startEngine: async () => {
        const isLatest = begin();
        try {
          const engineInfo = await engine.load();
          if (isLatest()) set({ engineStatus: "ready", engineInfo, restarts: engine.restarts });
        } catch (err: unknown) {
          if (isLatest()) set({ engineStatus: "unavailable", restarts: engine.restarts });
          if (!(err instanceof EngineError)) throw err;
        }
      },
      importBuild: (input) =>
        calculate(() =>
          Promise.resolve({
            input,
            build: (result) => ({
              id: newId(),
              origin: "import",
              input,
              result,
              createdAt: now(),
            }),
          }),
        ).then(save),
      classes: () => engine.classes(),
      tree: loadTree,
      explain: (build, stat) => {
        const cache = explained.get(build) ?? new Map<NumericOutputKey, Promise<Breakdown>>();
        explained.set(build, cache);
        const cached = cache.get(stat);
        if (cached !== undefined) return cached;
        const breakdown = engine.explain(build.input, stat);
        cache.set(stat, breakdown);
        breakdown.catch(() => {
          if (cache.get(stat) === breakdown) cache.delete(stat);
        });
        return breakdown;
      },
      configOptions: () => engine.configOptions(),
      editBuild: (id, change) => enqueue(() => edit(id, change)),
      editTree: (id, ...edits) => enqueue(() => edit(id, (xml) => editXml(xml, edits))),
      previewTreeEdit: async (id, change) => engine.editTree(await openXml(id), change),
      previewDiff: async (id, ...changes) => {
        const xml = await openXml(id);
        return engine.diff(xml, await editXml(xml, changes));
      },
      treePath: async (id, node) => engine.treePath(await openXml(id), node),
      treeSpec: async (id) => engine.treeSpec(await openXml(id)),
      variantOf: async (id, node) => (await engine.treeVariant(await openXml(id), node)).variant,
      setAscendancy: (id, ascendancy) => enqueue(() => changeAscendancy(id, ascendancy)),
      createBuild: (request) => calculateNew(request, { id: newId(), createdAt: now() }).then(save),
      updateBuild: (id, request) =>
        enqueue(() => {
          const current = get().build;
          if (current?.id !== id || current.origin !== "new") {
            return Promise.reject(new Error(`build ${id} is not an open new build`));
          }
          const kept = { id, createdAt: current.createdAt };
          return calculateNew(request, kept, current.input).then(save);
        }),
      openBuild: async (id) => {
        const current = get().build;
        if (current?.id === id) return current;
        const saved = await library.get(id);
        if (saved === undefined) throw new BuildNotSavedError(id);
        return calculate(() =>
          Promise.resolve({ input: saved.input, build: (result) => toLoaded(saved, result) }),
        );
      },
    };
  });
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
