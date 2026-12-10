import styles from "./Sparkline.module.css";

interface SparklineProps {
  readonly label: string;
  readonly values: readonly number[];
  readonly format: (value: number) => string;
}

const HEIGHT = 28;
const INSET = 5;

function points(values: readonly number[]): { readonly x: number; readonly y: number }[] {
  const min = Math.min(...values);
  const span = Math.max(...values) - min;
  const last = values.length - 1;
  return values.map((value, index) => ({
    x: (index / last) * 100,
    y: span === 0 ? HEIGHT / 2 : HEIGHT - INSET - ((value - min) / span) * (HEIGHT - 2 * INSET),
  }));
}

export function Sparkline({ label, values, format }: SparklineProps) {
  if (values.length < 2) {
    return (
      <span
        aria-hidden="true"
        className={styles.empty}
        title="The trend appears after the build changes"
      />
    );
  }
  const line = points(values);
  const newest = line.at(-1);
  return (
    <span
      role="img"
      aria-label={`${label} this session: ${values.map(format).join(", ")}`}
      className={styles.sparkline}
    >
      <svg viewBox={`0 0 100 ${String(HEIGHT)}`} preserveAspectRatio="none" aria-hidden="true">
        <polyline points={line.map(({ x, y }) => `${String(x)},${String(y)}`).join(" ")} />
      </svg>
      {newest !== undefined && (
        <span
          aria-hidden="true"
          className={styles.dot}
          style={{ left: `${String(newest.x)}%`, top: `${String((newest.y / HEIGHT) * 100)}%` }}
        />
      )}
      <span aria-hidden="true" className={styles.columns}>
        {values.map((value, index) => (
          <span key={index} className={styles.column}>
            <span className={styles.tip}>
              {label} {format(value)} · change {index + 1}
            </span>
          </span>
        ))}
      </span>
    </span>
  );
}
