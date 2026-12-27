import { TriangleAlert } from "lucide-react";

import { luaToString } from "../../lib/format/formatStat.ts";
import { typeset } from "../../lib/format/typography.ts";
import { cx } from "../../ui/cx.ts";
import styles from "./StatsSidebar.module.css";
import type { ShownResistance } from "./statValues.ts";

const DOMAIN = 90;

function clamp(value: number): number {
  return Math.min(DOMAIN, Math.max(0, value));
}

function problem(row: ShownResistance): string | undefined {
  if (row.immune) return undefined;
  if (row.raw < 0) return "Below 0%";
  if (row.cap !== undefined && row.raw < row.cap) {
    return `${String(row.cap - row.raw)}% below the ${String(row.cap)}% cap`;
  }
  return undefined;
}

function valueText(row: ShownResistance, issue: string | undefined): string {
  if (row.immune) return "Immune";
  const value = `${String(row.raw)}%`;
  if (issue !== undefined) return `${value}, ${issue}`;
  if (row.cap === undefined) return value;
  const over = Math.trunc(row.overCapRaw);
  return over > 0 ? `${value}, capped, ${String(over)}% over cap` : `${value}, capped`;
}

/** Report whether a resistance is at or above its cap. Immune and cap-less rows are never capped. */
export function isCapped(row: ShownResistance): boolean {
  return !row.immune && row.cap !== undefined && row.raw >= row.cap;
}

export function ResistanceMeter({
  row,
  label = row.def.label,
  className,
}: {
  readonly row: ShownResistance;
  readonly label?: string;
  readonly className?: string;
}) {
  return (
    <span
      role="meter"
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={DOMAIN}
      aria-valuenow={clamp(row.raw)}
      aria-valuetext={valueText(row, problem(row))}
      className={cx(styles.meter, className)}
    >
      <span
        className={cx(styles.meterFill, isCapped(row) && styles.capped)}
        style={{ width: `${String((clamp(row.raw) / DOMAIN) * 100)}%` }}
      />
      {row.cap !== undefined && (
        <span
          className={styles.capMarker}
          style={{ left: `${String((clamp(row.cap) / DOMAIN) * 100)}%` }}
        />
      )}
    </span>
  );
}

function shownValue(row: ShownResistance): { value: string; suffix: string | undefined } {
  if (row.immune) return { value: typeset(`${luaToString(row.raw)}%`), suffix: "(Immune)" };
  return { value: row.value, suffix: row.overCap };
}

export function ResistanceRow({ row }: { readonly row: ShownResistance }) {
  const issue = problem(row);
  const { value, suffix } = shownValue(row);
  return (
    <div className={cx(styles.row, styles.resistance)}>
      <dt className={styles.label}>
        <span className={cx(styles.mark, styles[row.def.colour])} aria-hidden="true" />
        {row.def.label}
      </dt>
      <dd className={styles.meterCell}>
        <ResistanceMeter row={row} />
      </dd>
      <dd className={cx(styles.value, row.raw < 0 && !row.immune && styles.warning)} title={issue}>
        {issue !== undefined && (
          <TriangleAlert className={styles.alert} size={14} strokeWidth={1.5} aria-hidden="true" />
        )}
        {value}
        {suffix !== undefined && <span className={styles.overCap}> {suffix}</span>}
        {issue !== undefined && <span className="visually-hidden">, {issue}</span>}
      </dd>
    </div>
  );
}
