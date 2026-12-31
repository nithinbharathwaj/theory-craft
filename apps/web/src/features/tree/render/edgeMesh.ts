import { edgePoints, type Point, type TreeEdge } from "./model.ts";

export const EDGE_STATES = ["unallocated", "allocated", "preview", "removal", "dimmed"] as const;

export type EdgeState = (typeof EDGE_STATES)[number];

export const EDGE_STATE_CODE: Readonly<Record<EdgeState, number>> = {
  unallocated: 0,
  allocated: 1,
  preview: 2,
  removal: 3,
  dimmed: 4,
};

export interface VertexRange {
  readonly first: number;
  readonly count: number;
}

export interface EdgeBuffers {
  readonly positions: Float32Array<ArrayBuffer>;
  readonly normals: Float32Array<ArrayBuffer>;
  readonly states: Float32Array<ArrayBuffer>;
  readonly indices: Uint32Array<ArrayBuffer>;
  readonly ranges: readonly VertexRange[];
}

const VERTICES_PER_SEGMENT = 4;
const QUAD = [0, 1, 2, 1, 3, 2] as const;

interface Segment {
  readonly a: Point;
  readonly b: Point;
  readonly normal: Point;
}

function segmentsOf(points: readonly Point[]): Segment[] {
  return points.slice(1).flatMap((b, i) => {
    const a = points[i];
    if (a === undefined) return [];
    const length = Math.hypot(b.x - a.x, b.y - a.y);
    if (length === 0) return [];
    return [{ a, b, normal: { x: -(b.y - a.y) / length, y: (b.x - a.x) / length } }];
  });
}

export function buildEdgeBuffers(
  edges: readonly TreeEdge[],
  positions: ReadonlyMap<number, Point>,
  arcStep: number,
): EdgeBuffers {
  const perEdge = edges.map((edge) => segmentsOf(edgePoints(edge, positions, arcStep)));
  const segmentCount = perEdge.reduce((sum, segments) => sum + segments.length, 0);
  const vertexCount = segmentCount * VERTICES_PER_SEGMENT;
  const buffers = {
    positions: new Float32Array(vertexCount * 2),
    normals: new Float32Array(vertexCount * 2),
    states: new Float32Array(vertexCount),
    indices: new Uint32Array(segmentCount * QUAD.length),
  };
  let vertex = 0;
  let index = 0;
  const ranges = perEdge.map((segments) => {
    const first = vertex;
    for (const { a, b, normal } of segments) {
      const corners: readonly (readonly [Point, number])[] = [
        [a, 1],
        [a, -1],
        [b, 1],
        [b, -1],
      ];
      for (const [k, [p, side]] of corners.entries()) {
        buffers.positions.set([p.x, p.y], (vertex + k) * 2);
        buffers.normals.set([normal.x * side, normal.y * side], (vertex + k) * 2);
      }
      buffers.indices.set(
        QUAD.map((q) => vertex + q),
        index,
      );
      vertex += VERTICES_PER_SEGMENT;
      index += QUAD.length;
    }
    return { first, count: vertex - first };
  });
  return { ...buffers, ranges };
}

export function writeEdgeStates(
  states: Float32Array,
  ranges: readonly VertexRange[],
  previous: readonly EdgeState[],
  next: readonly EdgeState[],
): VertexRange | undefined {
  let low = Number.POSITIVE_INFINITY;
  let high = Number.NEGATIVE_INFINITY;
  next.forEach((state, edge) => {
    const range = ranges[edge];
    if (range === undefined || range.count === 0 || previous[edge] === state) return;
    states.fill(EDGE_STATE_CODE[state], range.first, range.first + range.count);
    low = Math.min(low, range.first);
    high = Math.max(high, range.first + range.count);
  });
  return low > high ? undefined : { first: low, count: high - low };
}

export function mergeRanges(
  pending: VertexRange | undefined,
  span: VertexRange | undefined,
): VertexRange | undefined {
  if (pending === undefined) return span;
  if (span === undefined) return pending;
  const first = Math.min(pending.first, span.first);
  const end = Math.max(pending.first + pending.count, span.first + span.count);
  return { first, count: end - first };
}
