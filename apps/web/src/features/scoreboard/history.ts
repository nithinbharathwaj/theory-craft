import { z } from "zod";

/** The statuses a record can have, in the order `score.v1` lists them. */
const STATUSES = [
  "PASS",
  "FAIL",
  "MISSING",
  "PRESENT",
  "SKIP",
  "EXCLUDED",
  "DIVERGENCE",
  "ERROR",
] as const;

const count = z.number().int().nonnegative();

const GroupSchema = z.object({
  mode: z.enum(["oracle", "parser", "injected"]),
  level: z.string().regex(/^L[0-6]$/),
  records: count,
  statuses: z.record(z.enum(STATUSES), count),
  items: count,
  items_passing: count,
});

const ScoreSchema = z.object({
  schema: z.literal("score.v1"),
  commit: z.string().regex(/^[0-9a-f]{40}$/),
  comparator: z.string(),
  groups: z.array(GroupSchema),
});

export type Mode = z.infer<typeof GroupSchema>["mode"];

/** One mode and level's result in one nightly score. */
export interface GroupScore {
  readonly mode: Mode;
  readonly level: string;
  readonly records: number;
  readonly passingRecords: number;
  readonly items: number;
  readonly itemsPassing: number;
}

/** One nightly score: the commit it scored and its groups. */
export interface Score {
  readonly commit: string;
  readonly groups: readonly GroupScore[];
}

/** The scores of `history.jsonl`, oldest first, and how many lines were not `score.v1`. */
export interface History {
  readonly scores: readonly Score[];
  readonly unreadable: number;
}

/** One point of a group's trend: the score's commit and the group's counts in it. */
export interface TrendPoint {
  readonly commit: string;
  readonly items: number;
  readonly itemsPassing: number;
  readonly records: number;
  readonly passingRecords: number;
}

/** A mode and level's results over the history, oldest first. */
export interface Trend {
  readonly mode: Mode;
  readonly level: string;
  readonly points: readonly TrendPoint[];
}

function score(line: string): Score | undefined {
  let json: unknown;
  try {
    json = JSON.parse(line);
  } catch {
    return undefined;
  }
  const parsed = ScoreSchema.safeParse(json);
  if (!parsed.success) return undefined;
  return {
    commit: parsed.data.commit,
    groups: parsed.data.groups.map((group) => ({
      mode: group.mode,
      level: group.level,
      records: group.records,
      passingRecords: group.statuses.PASS,
      items: group.items,
      itemsPassing: group.items_passing,
    })),
  };
}

/** Parses `history.jsonl`, one `score.v1` line per nightly run, in append order. */
export function parseHistory(text: string): History {
  const lines = text.split("\n").filter((line) => line.trim() !== "");
  const scores = lines.map(score).filter((parsed) => parsed !== undefined);
  return { scores, unreadable: lines.length - scores.length };
}

const MODE_ORDER: readonly Mode[] = ["oracle", "parser", "injected"];

/** Each mode and level that any score has, in mode then level order, with its points. */
export function trends(scores: readonly Score[]): Trend[] {
  const byKey = new Map<string, { mode: Mode; level: string; points: TrendPoint[] }>();
  for (const { commit, groups } of scores) {
    for (const group of groups) {
      const key = `${group.mode} ${group.level}`;
      const trend = byKey.get(key) ?? { mode: group.mode, level: group.level, points: [] };
      trend.points.push({
        commit,
        items: group.items,
        itemsPassing: group.itemsPassing,
        records: group.records,
        passingRecords: group.passingRecords,
      });
      byKey.set(key, trend);
    }
  }
  return [...byKey.values()].sort(
    (a, b) =>
      MODE_ORDER.indexOf(a.mode) - MODE_ORDER.indexOf(b.mode) || a.level.localeCompare(b.level),
  );
}

/** The share of `part` in `whole`, from 0 to 1; 0 when `whole` is 0. */
export function share(part: number, whole: number): number {
  return whole === 0 ? 0 : part / whole;
}
