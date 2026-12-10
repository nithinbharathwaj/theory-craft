import type { ReactNode } from "react";

import styles from "./Tag.module.css";
import { cx } from "./cx.ts";

interface TagProps {
  readonly tone: "info" | "warning";
  readonly children: ReactNode;
}

export function Tag({ tone, children }: TagProps) {
  return <span className={cx(styles.tag, styles[tone])}>{children}</span>;
}
