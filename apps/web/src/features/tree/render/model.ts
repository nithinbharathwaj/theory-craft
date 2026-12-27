export interface Point {
  readonly x: number;
  readonly y: number;
}

export interface Box {
  readonly minX: number;
  readonly minY: number;
  readonly maxX: number;
  readonly maxY: number;
}

export type NodeKind =
  | "small"
  | "attribute"
  | "notable"
  | "keystone"
  | "jewelSocket"
  | "ascendancySmall"
  | "ascendancyNotable"
  | "ascendancyStart"
  | "classStart"
  | "centreArt";

export interface NodeOverlay {
  readonly alloc: string;
  readonly path: string;
  readonly unalloc: string;
}

export interface NodeArt {
  readonly icon: string | null;
  readonly overlay: NodeOverlay | null;
  readonly effect: string | null;
}

export interface TreeVariant {
  readonly effectId: number;
  readonly name: string | null;
  readonly stats: readonly string[];
}

export interface VariantRequirement {
  readonly node: number;
  readonly effect: number | null;
}

export interface TreeNode {
  readonly id: number;
  readonly position: Point;
  readonly kind: NodeKind;
  readonly hasEffectArt: boolean;
  readonly group: number;
  readonly name: string;
  readonly ascendancy: string | null;
  readonly art: NodeArt;
  readonly unlockConstraint: readonly number[];
  readonly classes: readonly string[];
  readonly variants: readonly TreeVariant[];
  readonly variantRequirement: VariantRequirement | null;
  readonly stats: readonly string[];
}

export interface TreeGroup {
  readonly id: number;
  readonly centre: Point;
}

export interface Arc {
  readonly centre: Point;
  readonly radius: number;
  readonly start: number;
  readonly sweep: number;
}

export type TreeEdge =
  | { readonly shape: "line"; readonly from: number; readonly to: number }
  | { readonly shape: "arc"; readonly from: number; readonly to: number; readonly arc: Arc };

export interface TreeModel {
  readonly nodes: readonly TreeNode[];
  readonly edges: readonly TreeEdge[];
  readonly groups: readonly TreeGroup[];
  readonly bounds: Box;
}

export const NODE_EXTENT: Readonly<Record<NodeKind, number>> = {
  small: 37,
  attribute: 37,
  notable: 66,
  keystone: 110,
  jewelSocket: 76,
  ascendancySmall: 37,
  ascendancyNotable: 66,
  ascendancyStart: 25,
  classStart: 268,
  centreArt: 380,
};

export const EFFECT_ART_EXTENT = 380;

export const NOTABLE_DIAMETER = 54;

export const SMALL_NODE_DIAMETER = 37;

export const ARC_STEP_RADIANS = (8 * Math.PI) / 180;

export const CLOSE_ARC_STEP_RADIANS = (2 * Math.PI) / 180;

export function pointOnCircle(centre: Point, radius: number, angle: number): Point {
  return { x: centre.x + radius * Math.sin(angle), y: centre.y - radius * Math.cos(angle) };
}

export function tessellateArc(arc: Arc, maxStep: number = ARC_STEP_RADIANS): Point[] {
  const segments = Math.max(1, Math.ceil(Math.abs(arc.sweep) / maxStep));
  return Array.from({ length: segments + 1 }, (_, i) =>
    pointOnCircle(arc.centre, arc.radius, arc.start + (arc.sweep * i) / segments),
  );
}

export function boxAround(centre: Point, diameter: number): Box {
  const r = diameter / 2;
  return { minX: centre.x - r, minY: centre.y - r, maxX: centre.x + r, maxY: centre.y + r };
}

export function boxOfPoints(points: readonly Point[]): Box {
  return {
    minX: Math.min(...points.map((p) => p.x)),
    minY: Math.min(...points.map((p) => p.y)),
    maxX: Math.max(...points.map((p) => p.x)),
    maxY: Math.max(...points.map((p) => p.y)),
  };
}

export function unionBox(boxes: readonly Box[]): Box {
  return {
    minX: Math.min(...boxes.map((b) => b.minX)),
    minY: Math.min(...boxes.map((b) => b.minY)),
    maxX: Math.max(...boxes.map((b) => b.maxX)),
    maxY: Math.max(...boxes.map((b) => b.maxY)),
  };
}

export function nodeBox(node: TreeNode): Box {
  const extent = NODE_EXTENT[node.kind];
  return boxAround(node.position, node.hasEffectArt ? Math.max(extent, EFFECT_ART_EXTENT) : extent);
}

export function edgePoints(
  edge: TreeEdge,
  positions: ReadonlyMap<number, Point>,
  arcStep: number = ARC_STEP_RADIANS,
): Point[] {
  if (edge.shape === "arc") return tessellateArc(edge.arc, arcStep);
  const from = positions.get(edge.from);
  const to = positions.get(edge.to);
  if (from === undefined || to === undefined) {
    throw new Error(`edge ${String(edge.from)}-${String(edge.to)} names a node the tree lacks`);
  }
  return [from, to];
}

export function buildTreeModel(
  nodes: readonly TreeNode[],
  edges: readonly TreeEdge[],
  groups: readonly TreeGroup[] = [],
): TreeModel {
  if (nodes.length === 0) throw new Error("a tree model needs at least one node");
  return { nodes, edges, groups, bounds: unionBox(nodes.map(nodeBox)) };
}
