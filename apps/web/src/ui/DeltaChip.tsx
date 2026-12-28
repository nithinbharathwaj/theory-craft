import styles from "./DeltaChip.module.css";
import { cx } from "./cx.ts";

interface DeltaChipProps {
  readonly label: string;
  readonly change: string;
  readonly percent: string | undefined;
  readonly up: boolean;
  readonly better: boolean;
}

function spoken(text: string): string {
  return text.replace(/^[+−]/, "").replace("%", " percent");
}

export function DeltaChip({ label, change, percent, up, better }: DeltaChipProps) {
  const name = [
    `${label} ${up ? "increases" : "decreases"} by ${spoken(change)}`,
    ...(percent === undefined ? [] : [spoken(percent)]),
    better ? "better" : "worse",
  ].join(", ");
  return (
    <span
      role="img"
      aria-label={name}
      className={cx(styles.chip, better ? styles.better : styles.worse)}
    >
      <span aria-hidden="true">{up ? "▲" : "▼"}</span> {change}
      {percent !== undefined && <span className={styles.percent}> ({percent})</span>}
    </span>
  );
}
