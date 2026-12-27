import { Circle, Star } from "lucide-react";

import { type SkillGroup, groupName } from "../../lib/build/skills.ts";
import { Button } from "../../ui/Button.tsx";
import { Tag } from "../../ui/Tag.tsx";
import { GemGlyph, levelQuality } from "./GemChip.tsx";
import styles from "./Skills.module.css";
import { useRovingFocus } from "./useRovingFocus.ts";

const SHOWN_SUPPORTS = 6;

interface SkillListProps {
  readonly groups: readonly SkillGroup[];
  readonly main: number | undefined;
  readonly selected: number;
  readonly mainCost: string | undefined;
  readonly onSelect: (group: number) => void;
  readonly onSetMain: (group: number) => void;
}

function supportsLabel(count: number): string {
  return count === 1 ? "1 support" : `${String(count)} supports`;
}

export function SkillList({
  groups,
  main,
  selected,
  mainCost,
  onSelect,
  onSetMain,
}: SkillListProps) {
  const roving = useRovingFocus(groups.length, "vertical", selected);
  return (
    <ul
      className={styles.list}
      aria-label="Skill list"
      onKeyDown={(event) => {
        if (roving.move(event)) return;
        if (event.key !== "m" && event.key !== "M") return;
        if (!(event.target instanceof HTMLElement)) return;
        const row = event.target.dataset.row;
        if (row === undefined) return;
        event.preventDefault();
        onSetMain(Number(row));
      }}
    >
      {groups.map((group, index) => {
        const name = groupName(group);
        const active = group.gems.find((gem) => !gem.support);
        const supports = group.gems.filter((gem) => gem.support);
        const isMain = index === main;
        const StarIcon = isMain ? Star : Circle;
        return (
          <li key={index} className={styles.row}>
            <button
              ref={roving.ref(index)}
              type="button"
              data-row={index}
              tabIndex={index === roving.active ? 0 : -1}
              aria-current={index === selected}
              aria-keyshortcuts="M"
              className={styles.rowButton}
              onFocus={() => {
                roving.setActive(index);
              }}
              onClick={() => {
                onSelect(index);
              }}
            >
              <StarIcon
                className={isMain ? styles.mainStar : styles.notMain}
                size={16}
                strokeWidth={1.5}
                aria-hidden="true"
              />
              <span className={styles.rowName}>
                <span className={group.enabled ? undefined : styles.struck}>{name}</span>
                {isMain && " "}
                {isMain && <span className="visually-hidden">(main skill)</span>}
              </span>{" "}
              {active !== undefined && (
                <span className={styles.levelQuality}>{levelQuality(active)}</span>
              )}{" "}
              {!group.enabled && <Tag tone="info">Off</Tag>}{" "}
              <span className={styles.rowMeta}>
                <span className={styles.supportIcons} aria-hidden="true">
                  {supports.slice(0, SHOWN_SUPPORTS).map((_, n) => (
                    <GemGlyph key={n} support />
                  ))}
                </span>
                {supportsLabel(supports.length)}
              </span>{" "}
              {isMain && mainCost !== undefined && (
                <span className={styles.rowCost}>{mainCost}</span>
              )}
            </button>
            {main === undefined && (
              <Button
                size="sm"
                variant="ghost"
                aria-label={`Set as main: ${name}`}
                onClick={() => {
                  onSetMain(index);
                }}
              >
                Set as main
              </Button>
            )}
          </li>
        );
      })}
    </ul>
  );
}
