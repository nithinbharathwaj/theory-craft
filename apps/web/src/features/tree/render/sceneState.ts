import { NUMBER } from "../../../styles/tokens.ts";
import type { EdgeState } from "./edgeMesh.ts";
import type { Lod } from "./lod.ts";
import type { NodeKind, TreeEdge, TreeNode } from "./model.ts";

export const SMALL_KINDS: ReadonlySet<NodeKind> = new Set([
  "small",
  "attribute",
  "ascendancySmall",
]);

export function isEdgeAllocated(edge: TreeEdge, allocated: ReadonlySet<number>): boolean {
  return allocated.has(edge.from) && allocated.has(edge.to);
}

export function edgeStates(
  edges: readonly TreeEdge[],
  allocated: ReadonlySet<number>,
): EdgeState[] {
  return edges.map((edge) => (isEdgeAllocated(edge, allocated) ? "allocated" : "unallocated"));
}

export function isNodeShownAt(kind: NodeKind, lod: Lod): boolean {
  if (lod > 0) return true;
  return !SMALL_KINDS.has(kind) && kind !== "centreArt";
}

export function isEffectArtShownAt(lod: Lod): boolean {
  return lod > 0;
}

export function effectArtAlpha(node: TreeNode, allocated: ReadonlySet<number>): number {
  return allocated.has(node.id)
    ? NUMBER["effect.tree.effectActiveAlpha"]
    : NUMBER["effect.tree.effectIdleAlpha"];
}
