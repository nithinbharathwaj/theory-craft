import { NUMBER } from "../../../styles/tokens.ts";
import type { EdgeState } from "./edgeMesh.ts";
import type { Lod } from "./lod.ts";
import type { NodeKind, TreeEdge, TreeNode } from "./model.ts";
import { NO_PREVIEW, type TreePreview } from "../treeViewStore.ts";

export const SMALL_KINDS: ReadonlySet<NodeKind> = new Set([
  "small",
  "attribute",
  "ascendancySmall",
]);

export function isEdgeAllocated(edge: TreeEdge, allocated: ReadonlySet<number>): boolean {
  return allocated.has(edge.from) && allocated.has(edge.to);
}

function edgeState(
  edge: TreeEdge,
  allocated: ReadonlySet<number>,
  preview: TreePreview,
  matches: ReadonlySet<number> | null,
): EdgeState {
  const both = isEdgeAllocated(edge, allocated);
  if (preview.kind === "path") {
    const { nodes } = preview;
    const reached = (id: number) => nodes.has(id) || allocated.has(id);
    const onPath = nodes.has(edge.from) || nodes.has(edge.to);
    if (onPath && reached(edge.from) && reached(edge.to)) return "preview";
  }
  if (preview.kind === "removal" && both) {
    if (preview.nodes.has(edge.from) || preview.nodes.has(edge.to)) return "removal";
  }
  if (matches !== null && !(matches.has(edge.from) && matches.has(edge.to))) return "dimmed";
  return both ? "allocated" : "unallocated";
}

export function edgeStates(
  edges: readonly TreeEdge[],
  allocated: ReadonlySet<number>,
  preview: TreePreview = NO_PREVIEW,
  matches: ReadonlySet<number> | null = null,
): EdgeState[] {
  return edges.map((edge) => edgeState(edge, allocated, preview, matches));
}

export function isNodeShownAt(kind: NodeKind, lod: Lod): boolean {
  if (lod > 0) return true;
  return !SMALL_KINDS.has(kind) && kind !== "centreArt";
}

export function isEffectArtShownAt(lod: Lod): boolean {
  return lod > 0;
}

export function effectArtAlpha(
  node: TreeNode,
  allocated: ReadonlySet<number>,
  preview: TreePreview = NO_PREVIEW,
): number {
  const onPath = preview.kind === "path" && preview.nodes.has(node.id);
  return allocated.has(node.id) || onPath
    ? NUMBER["effect.tree.effectActiveAlpha"]
    : NUMBER["effect.tree.effectIdleAlpha"];
}

export const REMOVAL_NODE_ALPHA = 0.5;

export function nodeAlpha(
  id: number,
  preview: TreePreview,
  matches: ReadonlySet<number> | null = null,
): number {
  if (preview.kind === "removal" && preview.nodes.has(id)) return REMOVAL_NODE_ALPHA;
  if (preview.kind === "path" && preview.nodes.has(id)) return 1;
  return matches === null || matches.has(id) ? 1 : NUMBER["effect.tree.searchDimAlpha"];
}
