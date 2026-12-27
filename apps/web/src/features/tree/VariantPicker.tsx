import { type KeyboardEvent, useId, useLayoutEffect, useRef, useState } from "react";

import { Button } from "../../ui/Button.tsx";
import { cx } from "../../ui/cx.ts";
import glass from "../../ui/glass.module.css";
import type { Point, TreeNode } from "./render/model.ts";
import styles from "./VariantPicker.module.css";

interface VariantPickerProps {
  readonly node: TreeNode;
  readonly at: Point;
  readonly current: number | null;
  readonly allocated: boolean;
  readonly onChoose: (effect: number) => void;
  readonly onClose: () => void;
}

export function VariantPicker({
  node,
  at,
  current,
  allocated,
  onChoose,
  onClose,
}: VariantPickerProps) {
  const titleId = useId();
  const name = useId();
  const root = useRef<HTMLDivElement>(null);
  const [chosen, setChosen] = useState(
    current ?? (allocated ? undefined : node.variants[0]?.effectId),
  );
  useLayoutEffect(() => {
    const radios = root.current;
    (
      radios?.querySelector<HTMLInputElement>("input:checked") ?? radios?.querySelector("input")
    )?.focus();
  }, []);
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key !== "Escape") return;
    event.preventDefault();
    onClose();
  };

  return (
    <div
      ref={root}
      role="dialog"
      aria-labelledby={titleId}
      className={cx(styles.picker, glass.glassFloat)}
      style={{ left: at.x, top: at.y }}
      onKeyDown={onKeyDown}
    >
      <form
        onSubmit={(event) => {
          event.preventDefault();
          if (chosen !== undefined) onChoose(chosen);
        }}
      >
        <fieldset className={styles.options}>
          <legend id={titleId} className={styles.title}>
            {node.name}
          </legend>
          {node.variants.map((variant) => (
            <label key={variant.effectId} className={styles.option}>
              <input
                type="radio"
                name={name}
                value={variant.effectId}
                checked={chosen === variant.effectId}
                onChange={() => {
                  setChosen(variant.effectId);
                }}
              />
              <span>
                <span className={styles.name}>
                  {variant.name ?? `Variant ${String(variant.effectId)}`}
                </span>
                {variant.stats.map((line) => (
                  <span key={line} className={styles.stat}>
                    {line}
                  </span>
                ))}
              </span>
            </label>
          ))}
        </fieldset>
        <div className={styles.actions}>
          <Button variant="ghost" onClick={onClose}>
            Cancel
          </Button>
          <Button type="submit" variant="primary" disabled={chosen === undefined}>
            {allocated ? "Choose" : "Allocate"}
          </Button>
        </div>
      </form>
    </div>
  );
}
