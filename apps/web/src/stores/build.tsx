import { type ReactNode, createContext, useContext } from "react";
import { type StoreApi, createStore, useStore } from "zustand";

import type { EngineClient } from "../engine/Engine.ts";
import { EngineError } from "../engine/EngineError.ts";
import type {
  Breakdown,
  BuildText,
  CalcResult,
  ClassInfo,
  EngineInfo,
  NumericOutputKey,
  TreeEdit,
  TreeOps,
  TreePath,
} from "../engine/contract.ts";
import {
  type NewCharacter,
  NewCharacterError,
  checkLevel,
  newBuildXml,
  resolveCharacter,
  startNodes,
} from "../features/new-build/buildXml.ts";
import type { TreeModel } from "../features/tree/render/model.ts";
import { type KpiHistory, recordHistory } from "../features/stats/kpiHistory.ts";
import {
  type SpecClass,
  TreeXmlError,
  applyTreeOps,
  readSpecClass,
  readVariant,
  setAscendancy,
} from "../features/tree/treeOps.ts";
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
  /** Ids of the allocated nodes; a new build holds only its start nodes. */
  readonly allocated: ReadonlySet<number>;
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
  readonly editBuild: (
    id: string,
    edit: (xml: string) => string | Promise<string>,
  ) => Promise<LoadedBuild | undefined>;
  readonly editTree: (id: string, ...edits: TreeEdit[]) => Promise<LoadedBuild | undefined>;
  readonly previewTreeEdit: (id: string, edit: TreeEdit) => Promise<TreeOps>;
  readonly treePath: (id: string, node: number) => Promise<TreePath>;
  readonly specClass: (id: string) => Promise<SpecClass>;
  readonly variantOf: (id: string, node: number) => Promise<number | null>;
  readonly setAscendancy: (
    id: string,
    ascendancy: string | null,
  ) => Promise<LoadedBuild | undefined>;
  readonly openBuild: (id: string) => Promise<LoadedBuild | undefined>;
  readonly classes: () => Promise<readonly ClassInfo[]>;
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

function savedStartNodes(
  { className, ascendancyName, level }: BuildCharacter,
  classes: readonly ClassInfo[],
): ReadonlySet<number> {
  const chosen = classes.find((c) => c.name === className);
  if (chosen === undefined) return new Set();
  const ascendancy = chosen.ascendancies.find((a) => a.name === ascendancyName) ?? null;
  return new Set(startNodes({ class: chosen, ascendancy, level }));
}

function toLoaded(
  saved: SavedBuild,
  result: CalcResult,
  classes: readonly ClassInfo[],
): LoadedBuild {
  const record = { id: saved.id, input: saved.input, createdAt: saved.createdAt, result };
  return saved.origin === "new"
    ? {
        ...record,
        origin: "new",
        name: saved.name,
        character: saved.character,
        allocated: savedStartNodes(saved.character, classes),
      }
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
    ): Promise<NewBuild | undefined> {
      checkLevel(character.level);
      return calculate(async (info) => {
        const classes = await engine.classes();
        const resolved = resolveCharacter(character, classes);
        const input: BuildText = {
          format: "xml",
          text: newBuildXml(character, classes, info.treeVersion),
        };
        const identity: BuildCharacter = {
          className: resolved.class.name,
          ascendancyName: resolved.ascendancy?.name ?? null,
          level: resolved.level,
        };
        const allocated: ReadonlySet<number> = new Set(startNodes(resolved));
        return {
          input,
          build: (result) => ({
            ...kept,
            origin: "new",
            name,
            input,
            result,
            character: identity,
            allocated,
          }),
        };
      });
    }

    function enqueue<T>(run: () => Promise<T>): Promise<T> {
      const next = edits.then(run, run);
      edits = next.catch(() => undefined);
      return next;
    }

    function openBuild(id: string): LoadedBuild {
      const current = get().build;
      if (current?.id !== id) throw new Error(`build ${id} is not open`);
      return current;
    }

    async function edit(
      id: string,
      change: (xml: string) => string | Promise<string>,
      ascendancyName?: string | null,
    ) {
      const current = openBuild(id);
      const input: BuildText = { format: "xml", text: await change(await buildXml(current.input)) };
      const rename = (build: LoadedBuild): LoadedBuild =>
        build.origin === "new" && ascendancyName !== undefined
          ? { ...build, character: { ...build.character, ascendancyName } }
          : build;
      return calculate(() =>
        Promise.resolve({ input, build: (result) => rename({ ...current, input, result }) }),
      ).then(save);
    }

    async function changeAscendancy(id: string, ascendancy: string | null) {
      const xml = await buildXml(openBuild(id).input);
      const { classId } = readSpecClass(xml);
      const [classes, model] = await Promise.all([engine.classes(), loadTree()]);
      const chosen = classes.find((c) => c.id === classId);
      if (chosen === undefined)
        throw new TreeXmlError(`class ${String(classId)} is not in the data`);
      const next =
        ascendancy === null ? null : chosen.ascendancies.find((a) => a.internalId === ascendancy);
      if (next === undefined) {
        throw new TreeXmlError(`${String(ascendancy)} is not one of the ${chosen.name}'s`);
      }
      return edit(id, (text) => setAscendancy(text, model, chosen, next), next?.name ?? null);
    }

    const loadTree = (): Promise<TreeModel> => {
      tree ??= engine.tree().catch((err: unknown) => {
        tree = undefined;
        throw err;
      });
      return tree;
    };

    const editBuild = (id: string, change: (xml: string) => string | Promise<string>) =>
      enqueue(() => edit(id, change));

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
      editBuild,
      editTree: (id, ...edits) =>
        editBuild(id, async (xml) => {
          const model = await loadTree();
          let text = xml;
          for (const edit of edits) {
            const { ops } = await engine.editTree(text, edit);
            text = applyTreeOps(text, ops, model);
          }
          return text;
        }),
      previewTreeEdit: async (id, change) =>
        engine.editTree(await buildXml(openBuild(id).input), change),
      treePath: async (id, node) => engine.treePath(await buildXml(openBuild(id).input), node),
      specClass: async (id) => readSpecClass(await buildXml(openBuild(id).input)),
      variantOf: async (id, node) => readVariant(await buildXml(openBuild(id).input), node),
      setAscendancy: (id, ascendancy) => enqueue(() => changeAscendancy(id, ascendancy)),
      createBuild: (request) => calculateNew(request, { id: newId(), createdAt: now() }).then(save),
      updateBuild: (id, request) => {
        const current = get().build;
        if (current?.id !== id || current.origin !== "new") {
          return Promise.reject(new Error(`build ${id} is not an open new build`));
        }
        return calculateNew(request, { id, createdAt: current.createdAt }).then(save);
      },
      openBuild: async (id) => {
        const current = get().build;
        if (current?.id === id) return current;
        const saved = await library.get(id);
        if (saved === undefined) throw new BuildNotSavedError(id);
        return calculate(async () => {
          const classes = saved.origin === "new" ? await engine.classes() : [];
          return { input: saved.input, build: (result) => toLoaded(saved, result, classes) };
        });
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
