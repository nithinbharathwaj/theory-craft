import { TriangleAlert } from "lucide-react";
import type { ReactNode } from "react";

import type { Output } from "../../engine/contract.ts";
import { cx } from "../../ui/cx.ts";
import { DeltaChip } from "../../ui/DeltaChip.tsx";
import { ResistanceRow } from "./ResistanceRow.tsx";
import styles from "./StatsSidebar.module.css";
import type { RowDef, StatGroup } from "./displayStats.ts";
import type { RowDelta } from "./statDeltas.ts";
import { type ShownResistance, type ShownStat, shownResistance, shownStat } from "./statValues.ts";

type Shown = ShownStat | ShownResistance;

function shownRows(group: StatGroup, output: Output): Shown[] {
  return group.rows.flatMap((def) => {
    const shown = def.kind === "stat" ? shownStat(def, output) : shownResistance(def, output);
    return shown === undefined ? [] : [shown];
  });
}

export function DeltaCell({ delta }: { readonly delta: RowDelta | undefined }): ReactNode {
  if (delta === undefined) return null;
  return (
    <dd className={styles.delta}>
      <DeltaChip label={delta.def.label} {...delta} />
    </dd>
  );
}

function StatRow({ row, delta }: { readonly row: ShownStat; readonly delta?: RowDelta }) {
  const warning = row.warning !== undefined;
  return (
    <div className={styles.row}>
      <dt className={styles.label}>
        <span
          className={cx(styles.mark, row.def.colour !== undefined && styles[row.def.colour])}
          aria-hidden="true"
        />
        {row.def.label}
      </dt>
      <dd
        className={cx(styles.value, warning ? styles.warning : row.negative && styles.negative)}
        title={row.warning}
      >
        {warning && (
          <TriangleAlert className={styles.alert} size={14} strokeWidth={1.5} aria-hidden="true" />
        )}
        {row.value}
        {row.overCap !== undefined && <span className={styles.overCap}> {row.overCap}</span>}
        {warning && <span className="visually-hidden">, {row.warning}</span>}
      </dd>
      <DeltaCell delta={delta} />
    </div>
  );
}

export function StatGroupSection({
  group,
  output,
  deltas,
}: {
  readonly group: StatGroup;
  readonly output: Output;
  readonly deltas?: ReadonlyMap<RowDef, RowDelta>;
}) {
  const rows = shownRows(group, output);
  if (rows.length === 0) return null;
  const headingId = `stats-${group.id}`;
  return (
    <div className={styles.group}>
      <h3 id={headingId} className={styles.groupTitle}>
        {group.title}
      </h3>
      <dl className={styles.rows}>
        {rows.map((row) => {
          const key = group.rows.indexOf(row.def);
          const delta = deltas?.get(row.def);
          return row.kind === "stat" ? (
            <StatRow key={key} row={row} {...(delta === undefined ? {} : { delta })} />
          ) : (
            <ResistanceRow key={key} row={row} extra={<DeltaCell delta={delta} />} />
          );
        })}
      </dl>
    </div>
  );
}
