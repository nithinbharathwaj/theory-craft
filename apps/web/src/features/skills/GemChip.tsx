import { Diamond, Hexagon } from "lucide-react";
import type { KeyboardEventHandler, Ref } from "react";

import type { SkillGem } from "../../lib/build/skills.ts";
import { cx } from "../../ui/cx.ts";
import { Tag } from "../../ui/Tag.tsx";
import styles from "./Skills.module.css";

export function levelQuality(gem: SkillGem): string {
  const shown = (value: number | undefined) => (value === undefined ? "–" : String(value));
  return `${shown(gem.level)}/${shown(gem.quality)}`;
}

export function GemGlyph({ support }: { readonly support: boolean }) {
  const Icon = support ? Diamond : Hexagon;
  return <Icon className={styles.glyph} size={16} strokeWidth={1.5} aria-hidden="true" />;
}

export function GemChipContent({ gem }: { readonly gem: SkillGem }) {
  return (
    <>
      <GemGlyph support={gem.support} />
      {gem.support && <span className="visually-hidden">Support</span>}{" "}
      <span className={styles.gemName}>{gem.name}</span>{" "}
      <span className={styles.levelQuality}>
        <span aria-hidden="true">{levelQuality(gem)}</span>
        <span className="visually-hidden">
          (level {gem.level ?? "unknown"}, quality {gem.quality ?? "unknown"}
          {gem.count === 1 ? "" : `, ${String(gem.count)} copies`})
        </span>
      </span>
      {!gem.enabled && " "}
      {!gem.enabled && <Tag tone="info">Off</Tag>}
    </>
  );
}

interface GemChipProps {
  readonly gem: SkillGem;
  readonly ref?: Ref<HTMLButtonElement>;
  readonly tabIndex: number;
  readonly describedBy: string;
  readonly onToggle: () => void;
  readonly onKeyDown: KeyboardEventHandler<HTMLButtonElement>;
  readonly onFocus: () => void;
}

export function GemChip({
  gem,
  ref,
  tabIndex,
  describedBy,
  onToggle,
  onKeyDown,
  onFocus,
}: GemChipProps) {
  return (
    <li>
      <button
        ref={ref}
        type="button"
        tabIndex={tabIndex}
        aria-pressed={gem.enabled}
        aria-describedby={describedBy}
        className={cx(styles.chip, gem.support && styles.support, !gem.enabled && styles.off)}
        onClick={onToggle}
        onKeyDown={onKeyDown}
        onFocus={onFocus}
      >
        <GemChipContent gem={gem} />
      </button>
    </li>
  );
}
