import type { Output } from "../../engine/contract.ts";

export const KPI_KEYS = ["Life", "EnergyShield", "Mana", "Spirit"] as const;

export type KpiKey = (typeof KPI_KEYS)[number];

export type KpiHistory = Readonly<Partial<Record<KpiKey, readonly number[]>>>;

export const HISTORY_LIMIT = 12;

export function appendHistory(history: KpiHistory, output: Output): KpiHistory {
  const next: Partial<Record<KpiKey, readonly number[]>> = { ...history };
  for (const key of KPI_KEYS) {
    const value = output[key];
    if (value === undefined || !Number.isFinite(value)) continue;
    next[key] = [...(history[key] ?? []), value].slice(-HISTORY_LIMIT);
  }
  return next;
}
