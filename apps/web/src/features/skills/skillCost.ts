import type { NumericOutputKey, Output } from "../../engine/contract.ts";
import { formatStat } from "../../lib/format/formatStat.ts";

const COSTS = [
  ["ManaCost", "Mana"],
  ["LifeCost", "Life"],
  ["ESCost", "Energy Shield"],
  ["RageCost", "Rage"],
  ["SoulCost", "Souls"],
] as const satisfies readonly (readonly [NumericOutputKey, string])[];

export function mainSkillCost(output: Output): string | undefined {
  const parts = COSTS.flatMap(([key, resource]) => {
    const value = output[key];
    if (value === undefined || value <= 0) return [];
    const shown = formatStat({ fmt: "d" }, value);
    return shown === undefined ? [] : [`${shown.value} ${resource}`];
  });
  return parts.length === 0 ? undefined : `Cost ${parts.join(", ")}`;
}
