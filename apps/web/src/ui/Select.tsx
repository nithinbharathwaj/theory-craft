import { ChevronDown } from "lucide-react";
import { type KeyboardEvent, useEffect, useId, useRef, useState } from "react";

import { cx } from "./cx.ts";
import glass from "./glass.module.css";
import styles from "./Select.module.css";

export interface SelectOption {
  readonly value: string;
  readonly label: string;
}

interface SelectProps {
  readonly label: string;
  readonly value: string;
  readonly options: readonly SelectOption[];
  readonly busy: boolean;
  readonly onChange: (value: string) => void;
}

function moved(key: string, active: number, count: number): number | undefined {
  switch (key) {
    case "ArrowDown":
      return Math.min(active + 1, count - 1);
    case "ArrowUp":
      return Math.max(active - 1, 0);
    case "Home":
    case "PageUp":
      return 0;
    case "End":
    case "PageDown":
      return count - 1;
    default:
      return undefined;
  }
}

export function Select({ label, value, options, busy, onChange }: SelectProps) {
  const labelId = useId();
  const listId = useId();
  const optionId = useId();
  const root = useRef<HTMLDivElement>(null);
  const [active, setActive] = useState<number | null>(null);
  const [wasBusy, setWasBusy] = useState(busy);
  if (busy !== wasBusy) {
    setWasBusy(busy);
    if (busy) setActive(null);
  }
  const selected = Math.max(
    options.findIndex((option) => option.value === value),
    0,
  );
  const open = active !== null && !busy;

  useEffect(() => {
    if (!open) return undefined;
    const outside = (event: PointerEvent) => {
      if (event.target instanceof Node && root.current?.contains(event.target) !== true) {
        setActive(null);
      }
    };
    document.addEventListener("pointerdown", outside);
    return () => {
      document.removeEventListener("pointerdown", outside);
    };
  }, [open]);

  const commit = (index: number) => {
    setActive(null);
    const option = options[index];
    if (option !== undefined && option.value !== value) onChange(option.value);
  };

  const typeahead = (key: string, from: number): number | undefined => {
    const letter = key.toLowerCase();
    const count = options.length;
    for (let step = 1; step <= count; step++) {
      const index = (from + step) % count;
      if (options[index]?.label.toLowerCase().startsWith(letter) === true) return index;
    }
    return undefined;
  };

  const onKey = (event: KeyboardEvent<HTMLDivElement>) => {
    if (busy || options.length === 0) return;
    const { key } = event;
    if (!open) {
      if (["ArrowDown", "ArrowUp", "Enter", " "].includes(key)) {
        event.preventDefault();
        setActive(selected);
      } else if (key === "Home" || key === "End") {
        event.preventDefault();
        setActive(key === "Home" ? 0 : options.length - 1);
      } else if (key.length === 1) {
        setActive(typeahead(key, selected) ?? selected);
      }
      return;
    }
    if (key === "Enter" || key === " ") {
      event.preventDefault();
      commit(active);
    } else if (key === "Escape") {
      event.preventDefault();
      setActive(null);
    } else if (key === "Tab") {
      setActive(null);
    } else {
      const next =
        moved(key, active, options.length) ??
        (key.length === 1 ? typeahead(key, active) : undefined);
      if (next !== undefined) {
        event.preventDefault();
        setActive(next);
      }
    }
  };

  return (
    <div ref={root} className={styles.root}>
      <span id={labelId} className="visually-hidden">
        {label}
      </span>
      <div
        role="combobox"
        tabIndex={0}
        className={styles.trigger}
        aria-labelledby={labelId}
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-controls={listId}
        aria-disabled={busy || undefined}
        aria-busy={busy || undefined}
        aria-activedescendant={open ? `${optionId}-${String(active)}` : undefined}
        onClick={() => {
          if (!busy) setActive(open ? null : selected);
        }}
        onKeyDown={onKey}
      >
        <span>{options[selected]?.label}</span>
        <ChevronDown size={16} strokeWidth={1.5} aria-hidden="true" />
      </div>
      <div
        id={listId}
        role="listbox"
        aria-labelledby={labelId}
        hidden={!open}
        className={cx(styles.list, glass.glassFloat)}
      >
        {options.map((option, index) => (
          <div
            key={option.value}
            id={`${optionId}-${String(index)}`}
            role="option"
            aria-selected={index === selected}
            className={cx(styles.option, index === active && styles.active)}
            onPointerDown={(event) => {
              event.preventDefault();
            }}
            onClick={() => {
              commit(index);
            }}
          >
            {option.label}
          </div>
        ))}
      </div>
    </div>
  );
}
