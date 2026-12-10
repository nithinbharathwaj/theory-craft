import type { NumericOutputKey, Output } from "../../engine/contract.ts";
import { BentoTile } from "../../ui/bento/BentoTile.tsx";
import { cx } from "../../ui/cx.ts";
import type { StatColour } from "../stats/displayStats.ts";
import { CountingValue, KpiGrid } from "../stats/KpiGrid.tsx";
import type { KpiHistory } from "../stats/kpiHistory.ts";
import { kpiValue } from "../stats/statValues.ts";
import styles from "./StatTiles.module.css";

interface TileStat {
  readonly key: NumericOutputKey;
  readonly label: string;
  readonly colour: StatColour;
}

const ATTRIBUTES: readonly TileStat[] = [
  { key: "Str", label: "Strength", colour: "str" },
  { key: "Dex", label: "Dexterity", colour: "dex" },
  { key: "Int", label: "Intelligence", colour: "int" },
];

const DEFENCES: readonly TileStat[] = [
  { key: "Armour", label: "Armour", colour: "armour" },
  { key: "Evasion", label: "Evasion", colour: "evasion" },
  { key: "EnergyShield", label: "Energy shield", colour: "es" },
];

function StatList({
  stats,
  output,
}: {
  readonly stats: readonly TileStat[];
  readonly output: Output;
}) {
  const values = stats.map((stat) => output[stat.key] ?? 0);
  const highest = Math.max(...values);
  return (
    <dl className={styles.statList}>
      {stats.map((stat) => {
        const raw = output[stat.key];
        return (
          <div key={stat.key} className={styles.statRow}>
            <dt className={styles.statLabel}>
              <span className={cx(styles.mark, styles[stat.colour])} aria-hidden="true" />
              {stat.label}
            </dt>
            <dd className={cx(styles.statValue, raw === highest && highest > 0 && styles.highest)}>
              {raw === undefined || !Number.isFinite(raw) ? (
                kpiValue(output, stat.key)
              ) : (
                <CountingValue value={raw} text={kpiValue(output, stat.key)} />
              )}
            </dd>
          </div>
        );
      })}
    </dl>
  );
}

interface StatTileProps {
  readonly output: Output | undefined;
}

export function AttributesTile({ output }: StatTileProps) {
  return (
    <BentoTile span="quarter" title="Attributes" spot loading={output === undefined}>
      {output !== undefined && <StatList stats={ATTRIBUTES} output={output} />}
    </BentoTile>
  );
}

export function DefencesTile({ output }: StatTileProps) {
  return (
    <BentoTile span="quarter" title="Defences" spot loading={output === undefined}>
      {output !== undefined && <StatList stats={DEFENCES} output={output} />}
    </BentoTile>
  );
}

export function PoolsTile({ output, history }: StatTileProps & { readonly history: KpiHistory }) {
  return (
    <BentoTile
      span="full"
      title="Pools"
      loading={output === undefined}
      className={cx(styles.pools)}
    >
      {output !== undefined && (
        <KpiGrid output={output} history={history} className={cx(styles.poolGrid)} />
      )}
    </BentoTile>
  );
}
