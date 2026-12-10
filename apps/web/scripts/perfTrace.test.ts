// @vitest-environment node
import { describe, expect, it } from "vitest";

import { type TraceEvent, summarizeTrace } from "./perfTrace.ts";

function frame(state: string): TraceEvent {
  return { name: "PipelineReporter", ph: "b", args: { frame_reporter: { state } } };
}

function task(name: string, ms: number): TraceEvent {
  return { name, ph: "X", dur: ms * 1000 };
}

describe("summarizeTrace", () => {
  it("counts presented, partial and dropped frames from the frame reporter's begin events", () => {
    const summary = summarizeTrace(
      [
        frame("STATE_PRESENTED_ALL"),
        frame("STATE_PRESENTED_ALL"),
        frame("STATE_PRESENTED_PARTIAL"),
        frame("STATE_DROPPED"),
        frame("STATE_NO_UPDATE_DESIRED"),
        { name: "PipelineReporter", ph: "e" },
      ],
      8,
    );

    expect(summary.frames).toEqual({ presented: 2, partial: 1, dropped: 1 });
    expect(summary.withinBudget).toBe(false);
  });

  it("flags Paint and Layerize tasks longer than the limit, not those exactly at it", () => {
    const summary = summarizeTrace(
      [
        task("Paint", 1),
        task("Paint", 8),
        task("Paint", 8.5),
        task("Layerize", 2),
        task("Layout", 30),
      ],
      8,
    );

    expect(summary.tasks).toEqual({
      Paint: { count: 3, maxMs: 8.5, p95Ms: 8.5, overBudget: 1 },
      Layerize: { count: 1, maxMs: 2, p95Ms: 2, overBudget: 0 },
    });
    expect(summary.withinBudget).toBe(false);
  });

  it("is within budget with no dropped frames and every task under the limit", () => {
    const summary = summarizeTrace(
      [frame("STATE_PRESENTED_ALL"), frame("STATE_PRESENTED_PARTIAL"), task("Layerize", 7.9)],
      8,
    );

    expect(summary.withinBudget).toBe(true);
    expect(summary.tasks.Paint).toEqual({ count: 0, maxMs: 0, p95Ms: 0, overBudget: 0 });
  });
});
