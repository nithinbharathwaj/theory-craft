import { NOTABLE_DIAMETER, type Box, type Point } from "./model.ts";

export interface Size {
  readonly width: number;
  readonly height: number;
}

export interface Camera {
  readonly centre: Point;
  readonly scale: number;
}

export interface ZoomLimits {
  readonly min: number;
  readonly max: number;
}

export const RUBBER_BAND_RESISTANCE = 0.3;

export const SPRING_BACK_MS = 200;

export function toScreen(camera: Camera, viewport: Size, p: Point): Point {
  return {
    x: (p.x - camera.centre.x) * camera.scale + viewport.width / 2,
    y: (p.y - camera.centre.y) * camera.scale + viewport.height / 2,
  };
}

export function toTree(camera: Camera, viewport: Size, s: Point): Point {
  return {
    x: (s.x - viewport.width / 2) / camera.scale + camera.centre.x,
    y: (s.y - viewport.height / 2) / camera.scale + camera.centre.y,
  };
}

export function visibleBox(camera: Camera, viewport: Size): Box {
  const halfWidth = viewport.width / 2 / camera.scale;
  const halfHeight = viewport.height / 2 / camera.scale;
  return {
    minX: camera.centre.x - halfWidth,
    minY: camera.centre.y - halfHeight,
    maxX: camera.centre.x + halfWidth,
    maxY: camera.centre.y + halfHeight,
  };
}

function scaleToFit(box: Box, viewport: Size, fraction: number): number {
  const width = Math.max(box.maxX - box.minX, Number.MIN_VALUE);
  const height = Math.max(box.maxY - box.minY, Number.MIN_VALUE);
  return fraction * Math.min(viewport.width / width, viewport.height / height);
}

export function zoomLimits(
  bounds: Box,
  viewport: Size,
  fitFraction: number,
  maxNotablePx: number,
): ZoomLimits {
  const min = scaleToFit(bounds, viewport, fitFraction);
  return { min, max: Math.max(min, maxNotablePx / NOTABLE_DIAMETER) };
}

export function clampScale(scale: number, limits: ZoomLimits): number {
  return Math.min(limits.max, Math.max(limits.min, scale));
}

export function zoomAbout(
  camera: Camera,
  viewport: Size,
  anchor: Point,
  factor: number,
  limits: ZoomLimits,
): Camera {
  const scale = clampScale(camera.scale * factor, limits);
  const p = toTree(camera, viewport, anchor);
  const keep = camera.scale / scale;
  return {
    centre: {
      x: p.x - (p.x - camera.centre.x) * keep,
      y: p.y - (p.y - camera.centre.y) * keep,
    },
    scale,
  };
}

export function panBy(camera: Camera, dx: number, dy: number): Camera {
  return {
    centre: { x: camera.centre.x - dx / camera.scale, y: camera.centre.y - dy / camera.scale },
    scale: camera.scale,
  };
}

export function fit(box: Box, viewport: Size, padding: number, limits: ZoomLimits): Camera {
  return {
    centre: { x: (box.minX + box.maxX) / 2, y: (box.minY + box.maxY) / 2 },
    scale: clampScale(scaleToFit(box, viewport, 1 / (1 + padding)), limits),
  };
}

export function rubberBand(value: number, min: number, max: number, resistance: number): number {
  if (value < min) return min - (min - value) * resistance;
  if (value > max) return max + (value - max) * resistance;
  return value;
}

export function constrainPan(raw: Camera, bounds: Box, resistance: number): Camera {
  return {
    centre: {
      x: rubberBand(raw.centre.x, bounds.minX, bounds.maxX, resistance),
      y: rubberBand(raw.centre.y, bounds.minY, bounds.maxY, resistance),
    },
    scale: raw.scale,
  };
}

export function clampCentre(camera: Camera, bounds: Box): Camera {
  return constrainPan(camera, bounds, 0);
}

export function zoomWithin(
  camera: Camera,
  viewport: Size,
  anchor: Point,
  factor: number,
  limits: ZoomLimits,
  bounds: Box,
): Camera {
  return clampCentre(zoomAbout(camera, viewport, anchor, factor, limits), bounds);
}
