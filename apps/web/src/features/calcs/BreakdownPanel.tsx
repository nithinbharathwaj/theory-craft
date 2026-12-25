import { useState } from "react";

import type { Breakdown } from "../../engine/contract.ts";
import { Banner } from "../../ui/Banner.tsx";
import { Button } from "../../ui/Button.tsx";
import { Chip } from "../../ui/Chip.tsx";
import { Skeleton } from "../../ui/Skeleton.tsx";
import { NOT_CALCULATED } from "../stats/statValues.ts";
import { BreakdownTable } from "./BreakdownTable.tsx";
import styles from "./Calcs.module.css";
import {
  type BreakdownSection,
  GROUP_LABELS,
  type SourceGroup,
  breakdownText,
  groupCounts,
  toSections,
} from "./breakdown.ts";
import type { BreakdownState } from "./useBreakdown.ts";

interface BreakdownPanelProps {
  readonly label: string;
  readonly value: string | undefined;
  readonly state: BreakdownState;
  readonly retry: () => void;
}

function copy(text: string): void {
  void navigator.clipboard.writeText(text).catch(() => undefined);
}

function errorDetails(error: unknown): string {
  return error instanceof Error ? `${error.name}: ${error.message}` : String(error);
}

function FormulaStrip({
  sections,
  value,
}: {
  readonly sections: readonly BreakdownSection[];
  readonly value: string;
}) {
  const override = sections.find((section) => section.id === "override");
  const parts = override === undefined ? sections : [override];
  return (
    <p className={styles.formula} aria-label="Formula">
      {parts.map((section, index) => (
        <span key={section.id} className={styles.formulaPart}>
          {index > 0 && (
            <span className={styles.operator}>{section.id === "flat" ? "+" : "×"}</span>
          )}
          <span className={styles.token}>
            <span>{section.total}</span>
            <span className="caption">{section.id}</span>
          </span>
        </span>
      ))}
      <span className={styles.operator}>=</span>
      <span className={styles.token}>{value}</span>
    </p>
  );
}

function Sections({
  label,
  value,
  breakdown,
}: {
  readonly label: string;
  readonly value: string;
  readonly breakdown: NonNullable<Breakdown>;
}) {
  const [groups, setGroups] = useState<ReadonlySet<SourceGroup>>(new Set());
  const all = toSections(breakdown);
  const sections = toSections(breakdown, groups);
  const toggle = (group: SourceGroup) => {
    const next = new Set(groups);
    if (!next.delete(group)) next.add(group);
    setGroups(next);
  };
  return (
    <>
      <FormulaStrip sections={all} value={value} />
      <div className={styles.toolbar}>
        <div role="group" aria-label="Filter sources" className={styles.chips}>
          {groupCounts(breakdown).map(([group, count]) => (
            <Chip
              key={group}
              selected={groups.has(group)}
              onClick={() => {
                toggle(group);
              }}
            >
              {GROUP_LABELS[group]} {count}
            </Chip>
          ))}
        </div>
        <Button
          size="sm"
          variant="ghost"
          onClick={() => {
            copy(breakdownText(label, value, all));
          }}
        >
          Copy breakdown
        </Button>
      </div>
      {sections.map((section) => (
        <BreakdownTable key={section.id} section={section} />
      ))}
    </>
  );
}

function Body({ label, value, state, retry }: BreakdownPanelProps & { readonly value: string }) {
  switch (state.status) {
    case "loading":
      return (
        <div aria-busy="true" className={styles.loading}>
          <span className="visually-hidden">Loading the breakdown</span>
          {[80, 65, 50].map((width) => (
            <Skeleton key={width} shape="line" width={`${String(width)}%`} />
          ))}
        </div>
      );
    case "error":
      return (
        <Banner
          tone="error"
          title="Couldn't break this stat down. The value in the sidebar is still correct."
          actions={
            <>
              <Button size="sm" onClick={retry}>
                Retry
              </Button>
              <Button
                size="sm"
                variant="ghost"
                onClick={() => {
                  copy(errorDetails(state.error));
                }}
              >
                Copy details
              </Button>
            </>
          }
        />
      );
    case "ready":
      if (state.breakdown === null) {
        return <p className={styles.empty}>A breakdown for this stat isn&rsquo;t available yet.</p>;
      }
      if (state.breakdown.length === 0) {
        return (
          <p className={styles.empty}>Nothing modifies this stat; it&rsquo;s the base value.</p>
        );
      }
      return <Sections label={label} value={value} breakdown={state.breakdown} />;
    default: {
      const unreachable: never = state;
      throw new Error(`unknown breakdown state ${JSON.stringify(unreachable)}`);
    }
  }
}

export function BreakdownPanel({ label, value, state, retry }: BreakdownPanelProps) {
  return (
    <section aria-labelledby="calcs-stat" className={styles.panel}>
      <header className={styles.panelHeader}>
        <h2 id="calcs-stat" className={styles.statLabel}>
          {label}
        </h2>
        <span className={styles.kpi}>{value ?? NOT_CALCULATED}</span>
      </header>
      {value === undefined ? (
        <p className={styles.empty}>This stat isn&rsquo;t calculated yet.</p>
      ) : (
        <Body label={label} value={value} state={state} retry={retry} />
      )}
    </section>
  );
}
