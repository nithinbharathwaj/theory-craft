import type { ButtonHTMLAttributes, MouseEvent, ReactNode } from "react";

import styles from "./Button.module.css";
import { cx } from "./cx.ts";

type Variant = "primary" | "secondary" | "ghost" | "danger" | "icon";
type Size = "sm" | "md" | "lg";

interface ButtonProps extends Omit<
  ButtonHTMLAttributes<HTMLButtonElement>,
  "className" | "aria-disabled" | "aria-busy"
> {
  readonly variant?: Variant;
  readonly size?: Size;
  readonly busy?: boolean;
  readonly icon?: ReactNode;
  readonly trailingIcon?: ReactNode;
}

export function Button({
  variant = "secondary",
  size = "md",
  busy,
  disabled = false,
  icon,
  trailingIcon,
  children,
  onClick,
  type = "button",
  ...rest
}: ButtonProps) {
  const inert = disabled || busy === true;
  const click = (event: MouseEvent<HTMLButtonElement>) => {
    if (inert) {
      event.preventDefault();
      return;
    }
    onClick?.(event);
  };
  const trailing = trailingIcon !== undefined && (
    <span className={styles.trailing}>{trailingIcon}</span>
  );
  return (
    <button
      {...rest}
      type={type}
      aria-disabled={disabled || undefined}
      aria-busy={busy === true || undefined}
      className={cx(styles.button, styles[variant], styles[size], busy === true && styles.busy)}
      onClick={click}
    >
      {busy === undefined ? (
        <>
          {icon}
          {children}
          {trailing}
        </>
      ) : (
        <span className={styles.stack}>
          <span className={styles.layer} aria-hidden={busy || undefined}>
            {icon}
            {children}
            {trailing}
          </span>
          <span className={styles.layer} aria-hidden={!busy || undefined}>
            <span className={styles.spinner} />
            {children}
            {trailing}
          </span>
        </span>
      )}
    </button>
  );
}
