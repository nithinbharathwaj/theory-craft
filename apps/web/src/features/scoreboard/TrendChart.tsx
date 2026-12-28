import { formatPercent, shortCommit } from "./format.ts";
import { share, type Trend } from "./history.ts";
import styles from "./TrendChart.module.css";

const HEIGHT = 100;
const GRID = [1, 0.5, 0] as const;

interface TrendChartProps {
  readonly title: string;
  readonly trend: Trend;
}

function x(index: number, count: number): number {
  return count === 1 ? 50 : (index / (count - 1)) * 100;
}

/** The share of a trend's items that pass in every score, as a line on a 0–100% scale. */
export function TrendChart({ title, trend }: TrendChartProps) {
  const { points } = trend;
  const rates = points.map((point) => share(point.itemsPassing, point.items));
  const line = rates.map(
    (rate, index) => `${String(x(index, rates.length))},${String(HEIGHT * (1 - rate))}`,
  );
  const summary = points
    .map((point, index) => `${shortCommit(point.commit)} ${formatPercent(rates[index] ?? 0)}`)
    .join(", ");
  return (
    <figure className={styles.chart}>
      <div className={styles.axis} aria-hidden="true">
        {GRID.map((level) => (
          <span key={level}>{formatPercent(level)}</span>
        ))}
      </div>
      <div
        className={styles.plot}
        role="img"
        aria-label={`${title}, items passing by score: ${summary}`}
      >
        <svg viewBox={`0 0 100 ${String(HEIGHT)}`} preserveAspectRatio="none" aria-hidden="true">
          {GRID.map((level) => (
            <line
              key={level}
              className={styles.grid}
              x1="0"
              x2="100"
              y1={HEIGHT * (1 - level)}
              y2={HEIGHT * (1 - level)}
            />
          ))}
          {line.length > 1 && <polyline className={styles.line} points={line.join(" ")} />}
        </svg>
        {rates.map((rate, index) => (
          <span
            key={index}
            aria-hidden="true"
            className={styles.dot}
            style={{
              left: `${String(x(index, rates.length))}%`,
              top: `${String(100 * (1 - rate))}%`,
            }}
          />
        ))}
        <span aria-hidden="true" className={styles.columns}>
          {points.map((point, index) => (
            <span key={index} className={styles.column}>
              <span className={styles.tip}>
                {shortCommit(point.commit)} · {String(point.itemsPassing)} of {String(point.items)}{" "}
                items · {formatPercent(rates[index] ?? 0)}
              </span>
            </span>
          ))}
        </span>
      </div>
    </figure>
  );
}
