import { Plus, Star } from "lucide-react";
import { type Ref, useId, useState } from "react";

import { type SkillGroup, groupName } from "../../lib/build/skills.ts";
import { Button } from "../../ui/Button.tsx";
import { GemChip } from "./GemChip.tsx";
import type { SkillEditor } from "./useSkillEditor.ts";
import styles from "./Skills.module.css";
import { useRovingFocus } from "./useRovingFocus.ts";

interface SkillDetailProps {
  readonly group: SkillGroup;
  readonly index: number;
  readonly isMain: boolean;
  readonly mainCost: string | undefined;
  readonly unavailableId: string;
  readonly headingRef: Ref<HTMLHeadingElement>;
  readonly editor: SkillEditor;
}

function CountInput({
  count,
  onCommit,
}: {
  readonly count: number;
  readonly onCommit: (count: number) => void;
}) {
  const [text, setText] = useState(String(count));
  const commit = () => {
    const value = Number(text);
    if (Number.isInteger(value) && value >= 1) {
      if (value !== count) onCommit(value);
    } else setText(String(count));
  };
  return (
    <label className={styles.option}>
      Count
      <input
        type="number"
        min={1}
        step={1}
        inputMode="numeric"
        className={styles.count}
        value={text}
        onChange={(event) => {
          setText(event.target.value);
        }}
        onBlur={commit}
        onKeyDown={(event) => {
          if (event.key === "Enter") commit();
        }}
      />
    </label>
  );
}

export function SkillDetail({
  group,
  index,
  isMain,
  mainCost,
  unavailableId,
  headingRef,
  editor,
}: SkillDetailProps) {
  const headingId = useId();
  const hintId = useId();
  const name = groupName(group);
  const order = group.gems
    .map((gem, gemIndex) => ({ gem, gemIndex }))
    .toSorted((a, b) => Number(a.gem.support) - Number(b.gem.support));
  const roving = useRovingFocus(order.length, "horizontal");
  const activeIndex = group.gems.findIndex((gem) => !gem.support);
  const active = group.gems[activeIndex];

  return (
    <section className={styles.detail} aria-labelledby={headingId}>
      <header className={styles.detailHeader}>
        <h2 ref={headingRef} id={headingId} tabIndex={-1} className={styles.detailName}>
          {name}
        </h2>
        {isMain ? (
          <span className={styles.mainBadge}>
            <Star size={16} strokeWidth={1.5} aria-hidden="true" />
            Main skill
          </span>
        ) : (
          <Button
            size="sm"
            icon={<Star size={16} strokeWidth={1.5} aria-hidden="true" />}
            onClick={() => {
              editor.edit({ kind: "setMain", group: index });
            }}
          >
            Set as main
          </Button>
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
          {order.map(({ gem, gemIndex }, position) => (
            <GemChip
              key={gemIndex}
              ref={roving.ref(position)}
              gem={gem}
              tabIndex={position === roving.active ? 0 : -1}
              describedBy={hintId}
              onFocus={() => {
                roving.setActive(position);
              }}
              onToggle={() => {
                editor.undoable(
                  { kind: "setGemEnabled", group: index, gem: gemIndex, enabled: !gem.enabled },
                  `${gem.name} turned ${gem.enabled ? "off" : "on"}`,
                );
              }}
              onKeyDown={(event) => {
                if (roving.move(event)) return;
                if (event.key !== "Delete" || !gem.support) return;
                event.preventDefault();
                editor.undoable(
                  { kind: "removeGem", group: index, gem: gemIndex },
                  `${gem.name} removed`,
                );
              }}
            />
          ))}
        </ul>
      )}
      <p id={hintId} className="caption">
        Space turns a gem on or off. Delete removes a support.
      </p>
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
      <div className={styles.options}>
        <label className={styles.option}>
          <input
            type="checkbox"
            checked={group.enabled}
            onChange={(event) => {
              editor.edit({ kind: "setGroupEnabled", group: index, enabled: event.target.checked });
            }}
          />
          Enabled
        </label>
        <label className={styles.option}>
          <input
            type="checkbox"
            checked={group.includeInFullDps}
            onChange={(event) => {
              editor.edit({ kind: "setFullDps", group: index, include: event.target.checked });
            }}
          />
          Include in Full DPS
        </label>
        {active !== undefined && (
          <CountInput
            key={active.count}
            count={active.count}
            onCommit={(count) => {
              editor.edit({ kind: "setGemCount", group: index, gem: activeIndex, count });
            }}
          />
        )}
      </div>
      <p className={styles.summary}>
        {isMain ? (mainCost ?? "No cost") : "Cost is calculated for the main skill only."}
      </p>
    </section>
  );
}
