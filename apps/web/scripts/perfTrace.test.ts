// @vitest-environment node
import { describe, expect, it } from "vitest";

import { type TraceEvent, TraceEventSchema, summarizeTrace } from "./perfTrace.ts";

const CHROMIUM_158_FRAME = String.raw`{"args":{"frame_reporter":{"affects_smoothness":false,"checkerboarded_needs_raster":false,"checkerboarded_needs_record":false,"display_trace_id":-2664710756960131000,"frame_sequence":96,"frame_source":4294967296,"has_compositor_animation":false,"has_high_latency":false,"has_main_animation":false,"has_missing_content":false,"has_smooth_input_main":false,"layer_tree_host_id":1,"scroll_state":"SCROLL_NONE","state":"STATE_PRESENTED_ALL","surface_frame_trace_id":-2664710756960131000}},"cat":"cc,benchmark,disabled-by-default-devtools.timeline.frame","id2":{"local":"0x1"},"name":"PipelineReporter","ph":"b","pid":2420271,"tid":2420271,"ts":2814618827410}`;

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
    expect(summary.verdict).toBe("over budget");
  });

  it("counts a frame event as Chromium 158 writes it", () => {
    const event = TraceEventSchema.parse(JSON.parse(CHROMIUM_158_FRAME));

    expect(summarizeTrace([event], 8).frames).toEqual({ presented: 1, partial: 0, dropped: 0 });
  });

  it("reads the frame state under the chrome_frame_reporter key too", () => {
    const event: TraceEvent = {
      name: "PipelineReporter",
      ph: "b",
      args: { chrome_frame_reporter: { state: "STATE_DROPPED" } },
    };

    expect(summarizeTrace([event], 8).frames).toEqual({ presented: 0, partial: 0, dropped: 1 });
  });

  it("reports no frames recorded rather than a pass when the trace has no frame states", () => {
    const summary = summarizeTrace(
      [task("Paint", 1), { name: "PipelineReporter", ph: "b", args: {} }],
      8,
    );

    expect(summary.verdict).toBe("no frames recorded");
  });

  it("flags Paint and Layerize tasks longer than the limit, not those exactly at it", () => {
    const summary = summarizeTrace(
      [
        frame("STATE_PRESENTED_ALL"),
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
    expect(summary.verdict).toBe("over budget");
  });

  it("is within budget with no dropped frames and every task under the limit", () => {
    const summary = summarizeTrace(
      [frame("STATE_PRESENTED_ALL"), frame("STATE_PRESENTED_PARTIAL"), task("Layerize", 7.9)],
      8,
    );

    expect(summary.verdict).toBe("within budget");
    expect(summary.tasks.Paint).toEqual({ count: 0, maxMs: 0, p95Ms: 0, overBudget: 0 });
  });
});
