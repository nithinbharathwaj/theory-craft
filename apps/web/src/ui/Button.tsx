import type { ButtonHTMLAttributes, ReactNode } from "react";

import styles from "./Button.module.css";
import { cx } from "./cx.ts";

type Variant = "primary" | "secondary" | "ghost";

interface ButtonProps extends Omit<ButtonHTMLAttributes<HTMLButtonElement>, "className"> {
  readonly variant?: Variant;
  readonly busy?: boolean;
  readonly icon?: ReactNode;
}

export function Button({
  variant = "secondary",
  busy = false,
  icon,
  children,
  type = "button",
  ...rest
}: ButtonProps) {
  return (
    <button
      {...rest}
      type={type}
      aria-busy={busy || undefined}
      className={cx(styles.button, styles[variant], busy && styles.busy)}
    >
      {busy ? <span className={styles.spinner} aria-hidden="true" /> : icon}
      {children}
    </button>
  );
}
