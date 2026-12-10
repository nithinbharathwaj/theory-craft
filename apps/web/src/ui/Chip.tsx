import { Check } from "lucide-react";
import type { ButtonHTMLAttributes } from "react";

import styles from "./Chip.module.css";
import { cx } from "./cx.ts";

type ChipKind = "filter" | "pick";

interface ChipProps extends Omit<
  ButtonHTMLAttributes<HTMLButtonElement>,
  "className" | "aria-pressed" | "type"
> {
  readonly selected: boolean;
  readonly kind?: ChipKind;
}

export function Chip({ selected, kind = "filter", children, ...rest }: ChipProps) {
  return (
    <button
      {...rest}
      type="button"
      aria-pressed={selected}
      className={cx(styles.chip, selected && styles.selected)}
    >
      {kind === "filter" && selected && <Check size={16} strokeWidth={1.5} aria-hidden="true" />}
      {children}
    </button>
  );
}
