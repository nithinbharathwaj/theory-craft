import type { Point } from "./model.ts";

export interface PointerSample {
  readonly time: number;
  readonly x: number;
  readonly y: number;
}

export interface GlideStep {
  readonly delta: Point;
  readonly velocity: Point;
  readonly done: boolean;
}

export const VELOCITY_WINDOW_MS = 100;

export const STILL: Point = { x: 0, y: 0 };

export function addSample(
  samples: readonly PointerSample[],
  sample: PointerSample,
  windowMs: number = VELOCITY_WINDOW_MS,
): PointerSample[] {
  return [...samples.filter((s) => s.time >= sample.time - windowMs), sample];
}

export function releaseVelocity(samples: readonly PointerSample[]): Point {
  const first = samples[0];
  const last = samples.at(-1);
  if (first === undefined || last === undefined || last.time <= first.time) return STILL;
  const seconds = (last.time - first.time) / 1000;
  return { x: (last.x - first.x) / seconds, y: (last.y - first.y) / seconds };
}

export function glideStep(
  velocity: Point,
  dtMs: number,
  timeConstantMs: number,
  minSpeed: number,
): GlideStep {
  const decay = Math.exp(-dtMs / timeConstantMs);
  const travel = (timeConstantMs / 1000) * (1 - decay);
  const next = { x: velocity.x * decay, y: velocity.y * decay };
  return {
    delta: { x: velocity.x * travel, y: velocity.y * travel },
    velocity: next,
    done: Math.hypot(next.x, next.y) < minSpeed,
  };
}
