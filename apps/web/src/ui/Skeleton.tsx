import styles from "./Skeleton.module.css";
import { cx } from "./cx.ts";

interface SkeletonProps {
  readonly shape: "line" | "block";
  readonly width?: string;
  readonly height?: string;
}

export function Skeleton({ shape, width, height }: SkeletonProps) {
  return (
    <span
      aria-hidden="true"
      className={cx(styles.skeleton, styles[shape])}
      style={{ width, height }}
    />
  );
}
