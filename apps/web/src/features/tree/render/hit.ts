import { type CullGrid, queryBox } from "./cullGrid.ts";
import type { Lod } from "./lod.ts";
import { NODE_EXTENT, type NodeKind, type Point, type TreeNode, boxAround } from "./model.ts";
import { isNodeShownAt } from "./sceneState.ts";

export const MIN_HIT_RADIUS_PX = 8;

const PICKABLE: ReadonlySet<NodeKind> = new Set([
  "small",
  "attribute",
  "notable",
  "keystone",
  "jewelSocket",
  "ascendancySmall",
  "ascendancyNotable",
]);

const LARGEST_PICKABLE = Math.max(...Array.from(PICKABLE, (kind) => NODE_EXTENT[kind]));

export function hitNode(
  nodes: readonly TreeNode[],
  grid: CullGrid,
  point: Point,
  scale: number,
  lod: Lod,
): TreeNode | undefined {
  const reach = MIN_HIT_RADIUS_PX / scale;
  const candidates = queryBox(grid, boxAround(point, 2 * Math.max(reach, LARGEST_PICKABLE / 2)));
  let best: { readonly node: TreeNode; readonly distance: number } | undefined;
  for (const index of candidates) {
    const node = nodes[index];
    if (node === undefined || !PICKABLE.has(node.kind) || !isNodeShownAt(node.kind, lod)) continue;
    const distance = Math.hypot(node.position.x - point.x, node.position.y - point.y);
    if (distance > Math.max(reach, NODE_EXTENT[node.kind] / 2)) continue;
    if (best === undefined || distance < best.distance) best = { node, distance };
  }
  return best?.node;
}
