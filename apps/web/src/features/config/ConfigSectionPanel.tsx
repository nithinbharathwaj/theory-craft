import { ChevronDown } from "lucide-react";
import { useId, useState } from "react";

import type { ConfigValue } from "../../engine/contract.ts";
import { cx } from "../../ui/cx.ts";
import glass from "../../ui/glass.module.css";
import type { RowView, SectionView } from "./configModel.ts";
import styles from "./ConfigPage.module.css";
import { OptionRow } from "./OptionRow.tsx";

interface ConfigSectionPanelProps {
  readonly section: SectionView;
  readonly onChange: (view: RowView, value: ConfigValue | undefined) => void;
}

export function ConfigSectionPanel({ section, onChange }: ConfigSectionPanelProps) {
  const [open, setOpen] = useState(true);
  const titleId = useId();
  const bodyId = useId();
  return (
    <section className={cx(styles.panel, glass.glass)} aria-labelledby={titleId}>
      <h2 className={styles.panelHeading}>
        <button
          type="button"
          id={titleId}
          className={styles.panelToggle}
          aria-expanded={open}
          aria-controls={bodyId}
          onClick={() => {
            setOpen(!open);
          }}
        >
          {section.title}
          <ChevronDown
            size={16}
            strokeWidth={1.5}
            aria-hidden="true"
            className={cx(styles.chevron, !open && styles.chevronClosed)}
          />
        </button>
      </h2>
      <div id={bodyId} className={styles.panelBody} hidden={!open}>
        {section.groups.map((group) => (
          <div key={group.key} className={styles.group}>
            {group.label !== undefined && (
              <p className={cx(styles.groupLabel, group.dimmed && styles.dimmed)}>{group.label}</p>
            )}
            {group.rows.map((view) => (
              <OptionRow
                key={view.key}
                view={view}
                onChange={(value) => {
                  onChange(view, value);
                }}
              />
            ))}
          </div>
        ))}
      </div>
    </section>
  );
}
