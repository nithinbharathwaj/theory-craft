import { describe, expect, it } from "vitest";

import { addSample, glideStep, releaseVelocity, STILL } from "./inertia.ts";

describe("addSample", () => {
  it("drops samples older than the window", () => {
    const samples = [
      { time: 0, x: 0, y: 0 },
      { time: 50, x: 5, y: 0 },
    ];

    expect(addSample(samples, { time: 120, x: 12, y: 0 }).map((s) => s.time)).toEqual([50, 120]);
  });

  it("keeps a sample exactly at the window's edge", () => {
    expect(addSample([{ time: 20, x: 0, y: 0 }], { time: 120, x: 1, y: 0 })).toHaveLength(2);
  });
});

describe("releaseVelocity", () => {
  it("is the displacement over time in pixels per second", () => {
    const samples = [
      { time: 1000, x: 10, y: 10 },
      { time: 1040, x: 14, y: 30 },
      { time: 1050, x: 20, y: 40 },
    ];

    expect(releaseVelocity(samples)).toEqual({ x: 200, y: 600 });
  });

  it.each([
    ["no samples", []],
    ["one sample", [{ time: 5, x: 1, y: 1 }]],
    [
      "samples at one instant",
      [
        { time: 5, x: 1, y: 1 },
        { time: 5, x: 9, y: 9 },
      ],
    ],
  ])("is still for %s", (_, samples) => {
    expect(releaseVelocity(samples)).toEqual(STILL);
  });
});

describe("glideStep", () => {
  it("travels the integral of the decaying velocity", () => {
    const step = glideStep({ x: 1000, y: 0 }, 180, 180, 20);

    expect(step.delta.x).toBeCloseTo(180 * (1 - Math.exp(-1)));
    expect(step.velocity.x).toBeCloseTo(1000 * Math.exp(-1));
    expect(step.done).toBe(false);
  });

  it("covers the same distance in many small frames as in one large one", () => {
    let velocity = { x: 600, y: -300 };
    let x = 0;
    for (let frame = 0; frame < 10; frame += 1) {
      const step = glideStep(velocity, 16, 180, 0);
      x += step.delta.x;
      velocity = step.velocity;
    }

    expect(x).toBeCloseTo(glideStep({ x: 600, y: -300 }, 160, 180, 0).delta.x);
  });

  it("stops once the speed falls below the minimum", () => {
    expect(glideStep({ x: 15, y: 15 }, 16, 180, 20).done).toBe(true);
  });
});
