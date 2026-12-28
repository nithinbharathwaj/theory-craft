import { useCallback, useEffect, useMemo, useState } from "react";
import { Navigate, useParams } from "react-router";

import type { TreeEdit } from "../../engine/contract.ts";
import { type LoadedBuild, useBuildStore } from "../../stores/build.tsx";
import { Banner } from "../../ui/Banner.tsx";
import { Button } from "../../ui/Button.tsx";
import { PageTitle } from "../../ui/PageTitle.tsx";
import type { KpiHistory } from "../stats/kpiHistory.ts";
import { StatsSidebar } from "../stats/StatsSidebar.tsx";
import { rowDeltas } from "../stats/statDeltas.ts";
import { NUMBER } from "../../styles/tokens.ts";
import { AllocatedNodeList } from "./AllocatedNodeList.tsx";
import { type AscendancyFailure, AscendancySelect } from "./AscendancySelect.tsx";
import { type DiffPreview, type HoverPreview, NodeTooltip } from "./NodeTooltip.tsx";
import type { Point, TreeModel, TreeNode } from "./render/model.ts";
import type { TreeHover } from "./render/TreeController.ts";
import { type CreateTreeRenderer, TreeCanvas } from "./TreeCanvas.tsx";
import { createSearchIndex } from "./search.ts";
import { describeTreeEditFailure, isExpectedTreeEditFailure } from "./treeEditErrors.ts";
import { TreeSearch } from "./TreeSearch.tsx";
import { VariantPicker } from "./VariantPicker.tsx";
import styles from "./TreePage.module.css";
import { NO_PREVIEW, type TreePreview, createTreeViewStore } from "./treeViewStore.ts";

type TreeLoad =
  | { readonly status: "loading" }
  | { readonly status: "ready"; readonly model: TreeModel }
  | { readonly status: "failed" };

function useTreeModel(): { readonly load: TreeLoad; readonly retry: () => void } {
  const loadTree = useBuildStore((s) => s.tree);
  const [attempt, setAttempt] = useState(0);
  const [load, setLoad] = useState<TreeLoad>({ status: "loading" });
  useEffect(() => {
    let current = true;
    loadTree().then(
      (model) => {
        if (current) setLoad({ status: "ready", model });
      },
      () => {
        if (current) setLoad({ status: "failed" });
      },
    );
    return () => {
      current = false;
    };
  }, [loadTree, attempt]);
  return {
    load,
    retry: () => {
      setLoad({ status: "loading" });
      setAttempt((n) => n + 1);
    },
  };
}

interface LoadedPreview {
  readonly node: number;
  readonly build: LoadedBuild;
  readonly preview: HoverPreview;
}

interface Picker {
  readonly node: number;
  readonly at: Point;
  readonly current: number | null;
  readonly allocated: boolean;
}

interface EditFailure {
  readonly title: string;
  readonly message: string;
}

const PENDING: HoverPreview = { status: "pending" };

function reportUnexpected(error: unknown): void {
  if (!isExpectedTreeEditFailure(error)) globalThis.reportError(error);
}

function useHoverPreview(
  build: LoadedBuild,
  allocated: ReadonlySet<number>,
  hovered: number | undefined,
): HoverPreview | undefined {
  const treePath = useBuildStore((s) => s.treePath);
  const previewTreeEdit = useBuildStore((s) => s.previewTreeEdit);
  const [loaded, setLoaded] = useState<LoadedPreview | undefined>(undefined);
  useEffect(() => {
    if (hovered === undefined) return;
    let current = true;
    const request: Promise<HoverPreview> = allocated.has(hovered)
      ? previewTreeEdit(build.id, { kind: "dealloc", node: hovered }).then(({ ops }) => ({
          status: "removal",
          nodes: ops.flatMap((op) => (op.op === "dealloc" ? [op.node_id] : [])),
        }))
      : treePath(build.id, hovered).then(({ path }) =>
          path === null ? { status: "unreachable" } : { status: "path", nodes: path },
        );
    request.then(
      (preview) => {
        if (current) setLoaded({ node: hovered, build, preview });
      },
      (error: unknown) => {
        reportUnexpected(error);
        const preview: HoverPreview = {
          status: "failed",
          message: describeTreeEditFailure(error),
        };
        if (current) setLoaded({ node: hovered, build, preview });
      },
    );
    return () => {
      current = false;
    };
  }, [build, allocated, hovered, treePath, previewTreeEdit]);
  if (hovered === undefined) return undefined;
  return loaded?.node === hovered && loaded.build === build ? loaded.preview : PENDING;
}

interface LoadedDiff {
  readonly node: number;
  readonly build: LoadedBuild;
  readonly diff: DiffPreview;
}

const DIFF_PENDING: DiffPreview = { status: "pending" };

function useHoverDiff(
  build: LoadedBuild,
  allocated: ReadonlySet<number>,
  hovered: number | undefined,
): DiffPreview | undefined {
  const previewDiff = useBuildStore((s) => s.previewDiff);
  const [loaded, setLoaded] = useState<LoadedDiff | undefined>(undefined);
  useEffect(() => {
    if (hovered === undefined) return;
    let current = true;
    const show = (diff: DiffPreview) => {
      if (current) setLoaded({ node: hovered, build, diff });
    };
    const timer = setTimeout(() => {
      const kind = allocated.has(hovered) ? "dealloc" : "alloc";
      previewDiff(build.id, { kind, node: hovered }).then(
        ({ deltas, result }) => {
          show({ status: "ready", rows: rowDeltas(deltas, build.result.output, result.output) });
        },
        (error: unknown) => {
          reportUnexpected(error);
          show({ status: "failed" });
        },
      );
    }, NUMBER["motion.tree.hoverDebounceMs"]);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [build, allocated, hovered, previewDiff]);
  if (hovered === undefined) return undefined;
  return loaded?.node === hovered && loaded.build === build ? loaded.diff : DIFF_PENDING;
}

function viewPreview(preview: HoverPreview | undefined): TreePreview {
  if (preview?.status === "path") return { kind: "path", nodes: new Set(preview.nodes) };
  if (preview?.status === "removal") return { kind: "removal", nodes: new Set(preview.nodes) };
  return NO_PREVIEW;
}

interface TreeScreenProps {
  readonly build: LoadedBuild;
  readonly history: KpiHistory;
  readonly create?: CreateTreeRenderer;
}

/** The stats sidebar and passive tree of `build`, with the nodes the engine reports allocated. */
export function TreeScreen({ build, history, create }: TreeScreenProps) {
  const allocatedNodes = build.result.allocatedNodes;
  const allocated = useMemo(
    () => new Set(allocatedNodes.map((entry) => entry.node)),
    [allocatedNodes],
  );
  const weaponSets = useMemo(
    () =>
      new Map(
        allocatedNodes.flatMap((entry) =>
          entry.weaponSet === null ? [] : [[entry.node, entry.weaponSet] as const],
        ),
      ),
    [allocatedNodes],
  );
  const [store] = useState(() => createTreeViewStore(allocated));
  const { load, retry } = useTreeModel();
  const editTree = useBuildStore((s) => s.editTree);
  const variantOf = useBuildStore((s) => s.variantOf);
  const [hover, setHover] = useState<TreeHover | null>(null);
  const [picker, setPicker] = useState<Picker | null>(null);
  const [failure, setFailure] = useState<EditFailure | undefined>(undefined);
  const preview = useHoverPreview(build, allocated, hover?.node);
  const diff = useHoverDiff(build, allocated, hover?.node);
  const nodes = useMemo(
    () =>
      new Map<number, TreeNode>(
        load.status === "ready" ? load.model.nodes.map((node) => [node.id, node]) : [],
      ),
    [load],
  );
  useEffect(() => {
    store.getState().setAllocated(allocated);
  }, [store, allocated]);
  const shown = useMemo(() => viewPreview(preview), [preview]);
  useEffect(() => {
    store.getState().setPreview(shown);
  }, [store, shown]);

  const run = (title: string, ...edits: TreeEdit[]) => {
    setFailure(undefined);
    editTree(build.id, ...edits).catch((error: unknown) => {
      reportUnexpected(error);
      setFailure({ title, message: describeTreeEditFailure(error) });
    });
  };
  const nameOf = (node: number) => nodes.get(node)?.name ?? "this passive";
  const activate = (node: number) => {
    const removing = allocated.has(node);
    if (!removing && (nodes.get(node)?.variants.length ?? 0) > 0) {
      openPicker(node, hover?.at ?? { x: 0, y: 0 });
      return;
    }
    const name = nameOf(node);
    run(removing ? `Couldn't remove ${name}` : `Couldn't allocate ${name}`, {
      kind: removing ? "dealloc" : "alloc",
      node,
    });
  };
  const openMenu = ({ node, at }: TreeHover) => {
    if ((nodes.get(node)?.variants.length ?? 0) > 0) openPicker(node, at);
  };
  const openPicker = (node: number, at: Point) => {
    const isAllocated = allocated.has(node);
    setHover(null);
    variantOf(build.id, node).then(
      (current) => {
        setPicker({ node, at, current, allocated: isAllocated });
      },
      (error: unknown) => {
        reportUnexpected(error);
        setFailure({
          title: `Couldn't read the variant of ${nameOf(node)}`,
          message: describeTreeEditFailure(error),
        });
      },
    );
  };
  const choose = ({ node, allocated: isAllocated }: Picker, effect: number) => {
    setPicker(null);
    const name = nameOf(node);
    const variant: TreeEdit = { kind: "setVariant", node, effect };
    if (isAllocated) run(`Couldn't choose a variant for ${name}`, variant);
    else run(`Couldn't allocate ${name}`, variant, { kind: "alloc", node });
  };
  const pickedNode = picker === null ? undefined : nodes.get(picker.node);
  const ascendancyFailed = useCallback((kind: AscendancyFailure, error: unknown) => {
    reportUnexpected(error);
    setFailure({
      title: kind === "load" ? "Couldn't load the ascendancies" : "Couldn't change the ascendancy",
      message: describeTreeEditFailure(error),
    });
  }, []);
  const hoveredNode = hover === null ? undefined : nodes.get(hover.node);
  const search = useMemo(
    () => createSearchIndex(load.status === "ready" ? load.model.nodes : []),
    [load],
  );
  return (
    <div className={styles.layout}>
      <StatsSidebar
        result={build.result}
        history={history}
        preview={diff?.status === "ready" ? diff.rows : undefined}
      />
      <div className={styles.stage}>
        <PageTitle className="visually-hidden" documentTitle="Passive tree · theory-craft">
          Passive tree
        </PageTitle>
        {load.status === "loading" && (
          <p role="status" className={styles.loading}>
            Drawing the passive tree…
          </p>
        )}
        {load.status === "failed" && (
          <div className={styles.hud}>
            <Banner
              tone="error"
              title="The passive tree data couldn't be loaded. Reload to try again."
              alert
              actions={<Button onClick={retry}>Reload</Button>}
            />
          </div>
        )}
        {load.status === "ready" && (
          <>
            <TreeCanvas
              model={load.model}
              store={store}
              {...(create === undefined ? {} : { create })}
              fallback={<AllocatedNodeList model={load.model} allocated={allocated} />}
              onHover={setHover}
              onActivate={activate}
              onMenu={openMenu}
            />
            {picker !== null && pickedNode !== undefined && (
              <VariantPicker
                node={pickedNode}
                at={picker.at}
                current={picker.current}
                allocated={picker.allocated}
                onChoose={(effect) => {
                  choose(picker, effect);
                }}
                onClose={() => {
                  setPicker(null);
                }}
              />
            )}
            {picker === null &&
              hover !== null &&
              hoveredNode !== undefined &&
              preview !== undefined && (
                <NodeTooltip
                  node={hoveredNode}
                  at={hover.at}
                  allocated={allocated.has(hover.node)}
                  weaponSet={weaponSets.get(hover.node)}
                  preview={preview}
                  diff={diff}
                />
              )}
            <AscendancySelect build={build} onFailure={ascendancyFailed} />
            <div className={styles.hud}>
              <TreeSearch search={search} store={store} />
              {failure !== undefined && (
                <Banner
                  tone="error"
                  title={failure.title}
                  alert
                  actions={
                    <Button
                      onClick={() => {
                        setFailure(undefined);
                      }}
                    >
                      Dismiss
                    </Button>
                  }
                >
                  {failure.message}
                </Banner>
              )}
            </div>
          </>
        )}
      </div>
    </div>
  );
}

/** Route element of `/b/:buildId/tree`; redirects to `/` unless that build is the open one. */
export function TreePage({ create }: { readonly create?: CreateTreeRenderer } = {}) {
  const { buildId } = useParams();
  const build = useBuildStore((s) => s.build);
  const history = useBuildStore((s) =>
    buildId === undefined ? undefined : s.kpiHistory.get(buildId),
  );
  if (build === undefined || build.id !== buildId) return <Navigate to="/" replace />;
  return (
    <TreeScreen
      key={build.id}
      build={build}
      history={history ?? {}}
      {...(create === undefined ? {} : { create })}
    />
  );
}
