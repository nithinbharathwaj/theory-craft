import type { Output } from "../../engine/contract.ts";

export const KPI_KEYS = ["Life", "EnergyShield", "Mana", "Spirit"] as const;

export type KpiKey = (typeof KPI_KEYS)[number];

export type KpiHistory = Readonly<Partial<Record<KpiKey, readonly number[]>>>;

export const HISTORY_LIMIT = 12;

/** Append each finite KPI value of `output`, keeping the last `HISTORY_LIMIT` per KPI. */
export function appendHistory(history: KpiHistory, output: Output): KpiHistory {
  const next: Partial<Record<KpiKey, readonly number[]>> = { ...history };
  for (const key of KPI_KEYS) {
    const value = output[key];
    if (value === undefined || !Number.isFinite(value)) continue;
    next[key] = [...(history[key] ?? []), value].slice(-HISTORY_LIMIT);
  }
  return next;
}

export const BUILD_HISTORY_LIMIT = 20;

/** Append `output` to a build's history and mark the build most recent; drop the oldest builds past `BUILD_HISTORY_LIMIT`. */
export function recordHistory(
  histories: ReadonlyMap<string, KpiHistory>,
  buildId: string,
  output: Output,
): ReadonlyMap<string, KpiHistory> {
  const next = new Map(histories);
  const previous = next.get(buildId) ?? {};
  next.delete(buildId);
  next.set(buildId, appendHistory(previous, output));
  for (const oldest of next.keys()) {
    if (next.size <= BUILD_HISTORY_LIMIT) break;
    next.delete(oldest);
  }
  return next;
}
