import { Plus, Star } from "lucide-react";
import { type Ref, useId } from "react";

import { type SkillGroup, groupName } from "../../lib/build/skills.ts";
import { Button } from "../../ui/Button.tsx";
import { GemChip } from "./GemChip.tsx";
import styles from "./Skills.module.css";

interface SkillDetailProps {
  readonly group: SkillGroup;
  readonly isMain: boolean;
  readonly mainCost: string | undefined;
  readonly unavailableId: string;
  readonly headingRef: Ref<HTMLHeadingElement>;
}

function gemOrder(group: SkillGroup) {
  return group.gems
    .map((gem, gemIndex) => ({ gem, gemIndex }))
    .toSorted((a, b) => Number(a.gem.support) - Number(b.gem.support));
}

export function SkillDetail({
  group,
  isMain,
  mainCost,
  unavailableId,
  headingRef,
}: SkillDetailProps) {
  const headingId = useId();
  const order = gemOrder(group);
  return (
    <section className={styles.detail} aria-labelledby={headingId}>
      <header className={styles.detailHeader}>
        <h2 ref={headingRef} id={headingId} tabIndex={-1} className={styles.detailName}>
          {groupName(group)}
        </h2>
        {isMain && (
          <span className={styles.mainBadge}>
            <Star size={16} strokeWidth={1.5} aria-hidden="true" />
            Main skill
          </span>
        )}
      </header>
      {isMain && group.source !== undefined && (
        <p className="caption">
          This skill is granted by an item or passive. If the engine doesn&apos;t find what grants
          it, the damage shown may be for a different skill.
        </p>
      )}
      {order.length > 0 && (
        <ul aria-label="Gems" className={styles.chips}>
          {order.map(({ gem, gemIndex }) => (
            <GemChip key={gemIndex} gem={gem} />
          ))}
        </ul>
      )}
      <div>
        <Button
          variant="ghost"
          size="sm"
          disabled
          aria-describedby={unavailableId}
          icon={<Plus size={16} strokeWidth={1.5} aria-hidden="true" />}
        >
          Add support
        </Button>
      </div>
      <p className={styles.summary}>
        {isMain ? (mainCost ?? "No cost") : "Cost is calculated for the main skill only."}
      </p>
    </section>
  );
}
