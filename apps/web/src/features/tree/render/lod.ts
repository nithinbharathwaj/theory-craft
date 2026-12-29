import { SMALL_NODE_DIAMETER } from "./model.ts";

export type Lod = 0 | 1 | 2 | 3;

const LODS: readonly [Lod, Lod, Lod, Lod] = [0, 1, 2, 3];

export const LOD_THRESHOLDS_PX = [4, 12, 32] as const;

export const LOD_UP = 1.1;

export const LOD_DOWN = 0.9;

function levelAt(diameter: number, factor: number): number {
  return LOD_THRESHOLDS_PX.filter((threshold) => diameter >= threshold * factor).length;
}

export function nextLod(current: Lod, scale: number): Lod {
  const diameter = SMALL_NODE_DIAMETER * scale;
  const level = Math.max(levelAt(diameter, LOD_UP), Math.min(current, levelAt(diameter, LOD_DOWN)));
  return LODS[level] ?? 3;
}
