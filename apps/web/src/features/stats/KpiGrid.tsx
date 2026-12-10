import { useState } from "react";

import type { Output } from "../../engine/contract.ts";
import { cx } from "../../ui/cx.ts";
import { useCountUp } from "../../ui/fx/countUp.ts";
import { Sparkline } from "../../ui/Sparkline.tsx";
import styles from "./KpiGrid.module.css";
import type { KpiHistory, KpiKey } from "./kpiHistory.ts";
import { formatKpi, kpiValue } from "./statValues.ts";

interface Kpi {
  readonly key: KpiKey;
  readonly label: string;
  readonly mark: string | undefined;
  readonly unreserved?: "LifeUnreserved" | "ManaUnreserved";
}

const KPIS: readonly Kpi[] = [
  { key: "Life", label: "Life", mark: styles.life, unreserved: "LifeUnreserved" },
  { key: "EnergyShield", label: "Energy Shield", mark: styles.es },
  { key: "Mana", label: "Mana", mark: styles.mana, unreserved: "ManaUnreserved" },
  { key: "Spirit", label: "Spirit", mark: styles.spirit },
];

function secondary(output: Output, kpi: Kpi): string | undefined {
  if (kpi.unreserved === undefined) return undefined;
  const unreserved = output[kpi.unreserved];
  const total = output[kpi.key];
  if (unreserved === undefined || total === undefined || unreserved >= total) return undefined;
  return `Unreserved ${kpiValue(output, kpi.unreserved)}`;
}

function CountingFigure({ value }: { readonly value: number }) {
  const ref = useCountUp<HTMLSpanElement>(value, formatKpi);
  return <span ref={ref} />;
}

export function CountingValue({ value, text }: { readonly value: number; readonly text: string }) {
  return (
    <>
      <span aria-hidden="true">
        <CountingFigure value={value} />
      </span>
      <span className="visually-hidden">{text}</span>
    </>
  );
}

function useChanges(value: number | undefined): number {
  const [seen, setSeen] = useState(value);
  const [changes, setChanges] = useState(0);
  if (!Object.is(seen, value)) {
    setSeen(value);
    setChanges(changes + 1);
  }
  return changes;
}

interface KpiTileProps {
  readonly kpi: Kpi;
  readonly output: Output;
  readonly history: readonly number[];
}

function KpiTile({ kpi, output, history }: KpiTileProps) {
  const raw = output[kpi.key];
  const text = kpiValue(output, kpi.key);
  const changes = useChanges(raw);
  const extra = secondary(output, kpi);
  return (
    <div className={styles.tile}>
      <dt className={styles.label}>
        <span className={cx(styles.mark, kpi.mark)} aria-hidden="true" />
        {kpi.label}
      </dt>
      <dd className={styles.value}>
        {raw !== undefined && Number.isFinite(raw) ? (
          <CountingValue value={raw} text={text} />
        ) : (
          text
        )}
        {changes > 0 && <span key={changes} className={styles.sweep} aria-hidden="true" />}
      </dd>
      {extra !== undefined && <dd className="caption">{extra}</dd>}
      <dd className={styles.trend}>
        <Sparkline label={kpi.label} values={history} format={formatKpi} />
      </dd>
    </div>
  );
}

interface KpiGridProps {
  readonly output: Output;
  readonly history: KpiHistory;
  readonly className?: string;
}

export function KpiGrid({ output, history, className }: KpiGridProps) {
  return (
    <dl className={cx(styles.grid, className)}>
      {KPIS.map((kpi) => (
        <KpiTile key={kpi.key} kpi={kpi} output={output} history={history[kpi.key] ?? []} />
      ))}
    </dl>
  );
}
