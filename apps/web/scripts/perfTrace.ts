import { z } from "zod";

const FrameReporterSchema = z.object({ state: z.string() });

/** The fields of a Chrome trace event that `summarizeTrace` reads. */
export const TraceEventSchema = z.object({
  name: z.string(),
  ph: z.string(),
  dur: z.number().optional(),
  args: z
    .object({
      frame_reporter: FrameReporterSchema.optional(),
      chrome_frame_reporter: FrameReporterSchema.optional(),
    })
    .optional(),
});

export type TraceEvent = z.infer<typeof TraceEventSchema>;

export const BUDGETED_TASKS = ["Paint", "Layerize"] as const;

export type BudgetedTask = (typeof BUDGETED_TASKS)[number];

export interface FrameCounts {
  readonly presented: number;
  readonly partial: number;
  readonly dropped: number;
}

export interface TaskStats {
  readonly count: number;
  readonly maxMs: number;
  readonly p95Ms: number;
  readonly overBudget: number;
}

export type Verdict = "within budget" | "over budget" | "no frames recorded";

/** Frame counts, per-task stats and the verdict for one trace. */
export interface PerfSummary {
  readonly frames: FrameCounts;
  readonly tasks: Readonly<Record<BudgetedTask, TaskStats>>;
  readonly verdict: Verdict;
}

const FRAME_STATES = {
  STATE_PRESENTED_ALL: "presented",
  STATE_PRESENTED_PARTIAL: "partial",
  STATE_DROPPED: "dropped",
} as const satisfies Record<string, keyof FrameCounts>;

function isFrameState(state: string): state is keyof typeof FRAME_STATES {
  return Object.hasOwn(FRAME_STATES, state);
}

function countFrames(events: readonly TraceEvent[]): FrameCounts {
  const counts = { presented: 0, partial: 0, dropped: 0 };
  for (const event of events) {
    const reporter = event.args?.chrome_frame_reporter ?? event.args?.frame_reporter;
    const state = reporter?.state;
    if (event.name !== "PipelineReporter" || event.ph !== "b" || state === undefined) continue;
    if (isFrameState(state)) counts[FRAME_STATES[state]] += 1;
  }
  return counts;
}

function taskStats(events: readonly TraceEvent[], name: string, longMs: number): TaskStats {
  const durations = events
    .filter((event) => event.name === name && event.ph === "X")
    .map((event) => (event.dur ?? 0) / 1000)
    .toSorted((a, b) => a - b);
  const percentile = durations[Math.ceil(durations.length * 0.95) - 1] ?? 0;
  return {
    count: durations.length,
    maxMs: durations.at(-1) ?? 0,
    p95Ms: percentile,
    overBudget: durations.filter((ms) => ms > longMs).length,
  };
}

/**
 * Count presented and dropped frames and measure Paint and Layerize tasks in a trace.
 * Tasks longer than `longMs` count as over budget; the verdict is `no frames recorded` for an empty trace.
 */
export function summarizeTrace(events: readonly TraceEvent[], longMs: number): PerfSummary {
  const frames = countFrames(events);
  const tasks = {
    Paint: taskStats(events, "Paint", longMs),
    Layerize: taskStats(events, "Layerize", longMs),
  };
  const recorded = frames.presented + frames.partial + frames.dropped;
  const withinBudget =
    frames.dropped === 0 && BUDGETED_TASKS.every((t) => tasks[t].overBudget === 0);
  return {
    frames,
    tasks,
    verdict: recorded === 0 ? "no frames recorded" : withinBudget ? "within budget" : "over budget",
  };
}
