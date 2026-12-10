import type { Output } from "../../engine/contract.ts";
import { cx } from "../../ui/cx.ts";
import styles from "./StatsSidebar.module.css";
import { kpiValue } from "./statValues.ts";

interface Kpi {
  readonly key: "Life" | "EnergyShield" | "Mana" | "Spirit";
  readonly label: string;
  readonly colour: string | undefined;
  readonly unreserved?: "LifeUnreserved" | "ManaUnreserved";
}

const KPIS: readonly Kpi[] = [
  { key: "Life", label: "Life", colour: styles.life, unreserved: "LifeUnreserved" },
  { key: "EnergyShield", label: "Energy Shield", colour: styles.es },
  { key: "Mana", label: "Mana", colour: styles.mana, unreserved: "ManaUnreserved" },
  { key: "Spirit", label: "Spirit", colour: styles.spirit },
];

function secondary(output: Output, kpi: Kpi): string | undefined {
  if (kpi.unreserved === undefined) return undefined;
  const unreserved = output[kpi.unreserved];
  const total = output[kpi.key];
  if (unreserved === undefined || total === undefined || unreserved >= total) return undefined;
  return `Unreserved ${kpiValue(output, kpi.unreserved)}`;
}

export function KpiGrid({ output }: { readonly output: Output }) {
  return (
    <dl className={styles.kpis}>
      {KPIS.map((kpi) => {
        const extra = secondary(output, kpi);
        return (
          <div key={kpi.key} className={styles.kpi}>
            <dt className={cx("overline", kpi.colour)}>{kpi.label}</dt>
            <dd className={styles.kpiValue}>{kpiValue(output, kpi.key)}</dd>
            {extra !== undefined && <dd className="caption">{extra}</dd>}
          </div>
        );
      })}
    </dl>
  );
}
