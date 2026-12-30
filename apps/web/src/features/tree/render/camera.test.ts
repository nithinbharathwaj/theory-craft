import { describe, expect, it } from "vitest";

import {
  clampCentre,
  constrainPan,
  fit,
  panBy,
  rubberBand,
  toScreen,
  toTree,
  visibleBox,
  zoomAbout,
  zoomWithin,
  zoomLimits,
  type Camera,
} from "./camera.ts";

const viewport = { width: 800, height: 600 };
const camera: Camera = { centre: { x: 100, y: -50 }, scale: 0.5 };
const wide = { min: 0.01, max: 10 };

describe("toScreen", () => {
  it("puts the camera centre at the middle of the viewport", () => {
    expect(toScreen(camera, viewport, camera.centre)).toEqual({ x: 400, y: 300 });
  });

  it("is undone by toTree", () => {
    const screen = toScreen(camera, viewport, { x: 340, y: 72 });

    expect(toTree(camera, viewport, screen)).toEqual({ x: 340, y: 72 });
  });
});

describe("visibleBox", () => {
  it("spans the viewport in tree units", () => {
    expect(visibleBox(camera, viewport)).toEqual({ minX: -700, minY: -650, maxX: 900, maxY: 550 });
  });
});

describe("zoomLimits", () => {
  const bounds = { minX: -1000, minY: -500, maxX: 1000, maxY: 500 };

  it("fits the bounds at the fraction and caps a notable at the pixel size", () => {
    const limits = zoomLimits(bounds, viewport, 0.85, 96);

    expect(limits.min).toBeCloseTo(0.34);
    expect(limits.max).toBeCloseTo(96 / 54);
  });

  it("keeps the maximum at the fit when the viewport outgrows the cap", () => {
    const limits = zoomLimits({ minX: 0, minY: 0, maxX: 10, maxY: 10 }, viewport, 0.85, 96);

    expect(limits.max).toBe(limits.min);
  });
});

describe("zoomAbout", () => {
  it("keeps the tree point under the anchor fixed", () => {
    const anchor = { x: 650, y: 120 };
    const before = toTree(camera, viewport, anchor);

    const zoomed = zoomAbout(camera, viewport, anchor, 1.2, wide);

    expect(zoomed.scale).toBeCloseTo(0.6);
    const after = toTree(zoomed, viewport, anchor);
    expect(after.x).toBeCloseTo(before.x);
    expect(after.y).toBeCloseTo(before.y);
  });

  it("stops at the limit and still keeps the anchor fixed", () => {
    const anchor = { x: 10, y: 590 };
    const before = toTree(camera, viewport, anchor);

    const zoomed = zoomAbout(camera, viewport, anchor, 100, { min: 0.1, max: 2 });

    expect(zoomed.scale).toBe(2);
    const after = toTree(zoomed, viewport, anchor);
    expect(after.x).toBeCloseTo(before.x);
    expect(after.y).toBeCloseTo(before.y);
  });
});

describe("panBy", () => {
  it("moves the tree with the pointer", () => {
    expect(panBy(camera, 50, -20).centre).toEqual({ x: 0, y: -10 });
  });
});

describe("fit", () => {
  it("centres the box and leaves the padding around it", () => {
    const fitted = fit({ minX: 0, minY: 0, maxX: 400, maxY: 100 }, viewport, 0.15, wide);

    expect(fitted.centre).toEqual({ x: 200, y: 50 });
    expect(fitted.scale).toBeCloseTo(2 / 1.15);
  });

  it("clamps a single point to the maximum zoom", () => {
    const fitted = fit({ minX: 5, minY: 5, maxX: 5, maxY: 5 }, viewport, 0.15, wide);

    expect(fitted.scale).toBe(10);
  });
});

describe("rubberBand", () => {
  it.each([
    ["inside", 50, 50],
    ["at the lower limit", 0, 0],
    ["below the lower limit", -100, -30],
    ["above the upper limit", 200, 130],
  ])("resists %s", (_, value, expected) => {
    expect(rubberBand(value, 0, 100, 0.3)).toBeCloseTo(expected);
  });
});

describe("constrainPan", () => {
  const bounds = { minX: -100, minY: -100, maxX: 100, maxY: 100 };

  it("rubber-bands each axis past the bounds and keeps the scale", () => {
    const raw: Camera = { centre: { x: 200, y: -50 }, scale: 3 };

    expect(constrainPan(raw, bounds, 0.3)).toEqual({ centre: { x: 130, y: -50 }, scale: 3 });
  });

  it("springs back to the bounds when clamped", () => {
    const raw: Camera = { centre: { x: -400, y: 300 }, scale: 3 };

    expect(clampCentre(raw, bounds).centre).toEqual({ x: -100, y: 100 });
  });
});

describe("zoomWithin", () => {
  const bounds = { minX: -100, minY: -100, maxX: 100, maxY: 100 };

  it("keeps the centre inside the bounds when zooming out about an off-centre anchor", () => {
    const atEdge: Camera = { centre: { x: 100, y: -100 }, scale: 1 };

    const zoomed = zoomWithin(atEdge, viewport, { x: 10, y: 590 }, 1 / 1.2, wide, bounds);

    expect(zoomAbout(atEdge, viewport, { x: 10, y: 590 }, 1 / 1.2, wide).centre.x).toBeGreaterThan(
      100,
    );
    expect(zoomed).toEqual({ centre: { x: 100, y: -100 }, scale: 1 / 1.2 });
  });

  it("keeps the anchor fixed when the result stays inside the bounds", () => {
    const zoomed = zoomWithin(camera, viewport, { x: 410, y: 300 }, 1.2, wide, {
      minX: -1000,
      minY: -1000,
      maxX: 1000,
      maxY: 1000,
    });

    expect(zoomed).toEqual(zoomAbout(camera, viewport, { x: 410, y: 300 }, 1.2, wide));
  });
});
