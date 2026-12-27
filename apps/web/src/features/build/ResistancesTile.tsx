import { CircleCheck, TriangleAlert } from "lucide-react";
import { Link } from "react-router";

import type { Output } from "../../engine/contract.ts";
import { BentoTile } from "../../ui/bento/BentoTile.tsx";
import { cx } from "../../ui/cx.ts";
import { STAT_GROUPS, type ResistanceRowDef } from "../stats/displayStats.ts";
import { ResistanceMeter, isCapped } from "../stats/ResistanceRow.tsx";
import { type ShownResistance, shownResistance } from "../stats/statValues.ts";
import overview from "./BuildOverview.module.css";
import styles from "./StatTiles.module.css";

const RESISTANCES: readonly ResistanceRowDef[] = STAT_GROUPS.flatMap((group) =>
  group.rows.filter((row) => row.kind === "resistance"),
);

function atCap(row: ShownResistance): boolean {
  return row.immune || isCapped(row);
}

function resistanceCaption(row: ShownResistance): string | undefined {
  if (row.immune || row.cap === undefined) return undefined;
  if (row.raw < row.cap) return `${String(row.cap - row.raw)}% below the ${String(row.cap)}% cap`;
  const over = Math.trunc(row.overCapRaw);
  return over > 0 ? `Capped, ${String(over)}% over` : "Capped";
}

function ResistanceItem({ row }: { readonly row: ShownResistance }) {
  const capped = atCap(row);
  const caption = resistanceCaption(row);
  const Icon = capped ? CircleCheck : TriangleAlert;
  const name = row.def.label.replace(" Resistance", "");
  return (
    <li className={styles.resistance}>
      <div className={styles.statRow}>
        <span className={styles.statLabel}>
          <span className={cx(styles.mark, styles[row.def.colour])} aria-hidden="true" />
          {name}
        </span>
        <span className={cx(styles.resistanceValue, row.raw < 0 && !row.immune && styles.below)}>
          {row.immune ? "Immune" : row.value}
        </span>
      </div>
      <ResistanceMeter row={row} label={name} className={cx(styles.meter)} />
      {caption !== undefined && (
        <p className={cx(styles.meterCaption, capped && styles.cappedCaption)} aria-hidden="true">
          <Icon size={14} strokeWidth={1.5} />
          {caption}
        </p>
      )}
    </li>
  );
}

export function ResistancesTile({ output }: { readonly output: Output | undefined }) {
  const rows =
    output === undefined ? [] : RESISTANCES.flatMap((def) => shownResistance(def, output) ?? []);
  return (
    <BentoTile
      span="hero"
      title="Resistances"
      aside={
        <Link to="calcs?stat=FireResist" className={overview.textLink}>
          Breakdown
        </Link>
      }
      spot
      loading={output === undefined}
    >
      <p className={styles.verdict}>
        <span className={styles.verdictFigure}>
          {rows.filter(atCap).length} of {rows.length}
        </span>{" "}
        <span className="caption">at cap</span>
      </p>
      <ul className={styles.meters}>
        {rows.map((row) => (
          <ResistanceItem key={row.def.stat} row={row} />
        ))}
      </ul>
    </BentoTile>
  );
}
