import { TriangleAlert } from "lucide-react";
import { useId, useState } from "react";

import type { CalcResult } from "../../engine/contract.ts";
import { Banner } from "../../ui/Banner.tsx";
import { cx } from "../../ui/cx.ts";
import { Tag } from "../../ui/Tag.tsx";
import { LIMITED_SUPPORT_TEXT } from "../import/LimitedSupportNotice.tsx";
import { KpiGrid } from "./KpiGrid.tsx";
import { StatGroupSection, collectWarnings } from "./StatGroupSection.tsx";
import styles from "./StatsSidebar.module.css";
import { M1_STAT_GROUPS } from "./displayStats.ts";

interface StatsSidebarProps {
  readonly result: CalcResult;
  readonly mock: boolean;
}

function LimitedSupport({ unparsed }: { readonly unparsed: number }) {
  const [open, setOpen] = useState(false);
  const id = useId();
  return (
    <div className={styles.limited}>
      <button
        type="button"
        className={styles.tagButton}
        aria-expanded={open}
        aria-controls={id}
        onClick={() => {
          setOpen(!open);
        }}
      >
        <Tag tone="info">Limited support</Tag>
      </button>
      <div id={id} hidden={!open} className={styles.popover}>
        <p>{LIMITED_SUPPORT_TEXT}</p>
        <p className="caption">
          {unparsed === 1
            ? "1 modifier isn't understood"
            : `${String(unparsed)} modifiers aren't understood`}
          . <a href="#diagnostics">Show diagnostics</a>
        </p>
      </div>
    </div>
  );
}

export function StatsSidebar({ result, mock }: StatsSidebarProps) {
  const warnings = collectWarnings(M1_STAT_GROUPS, result.output);
  const unparsed = result.diagnostics.filter((d) => d.code === "unparsed-mod").length;
  return (
    <aside aria-label="Build stats" className={styles.sidebar}>
      <header className={styles.header}>
        <h2 className="display-small">Stats</h2>
        <div className={styles.tags}>
          {mock && (
            <Tag tone="warning">
              <TriangleAlert size={12} strokeWidth={1.5} aria-hidden="true" />
              Mock engine
            </Tag>
          )}
          <LimitedSupport unparsed={unparsed} />
        </div>
      </header>
      <div className={styles.scroll}>
        <KpiGrid output={result.output} />
        {warnings.length > 0 && (
          <Banner
            tone="warning"
            title={warnings.length === 1 ? "1 issue" : `${String(warnings.length)} issues`}
          >
            <ul>
              {warnings.map((warning) => (
                <li key={warning}>{warning}</li>
              ))}
            </ul>
          </Banner>
        )}
        {M1_STAT_GROUPS.map((group) => (
          <StatGroupSection key={group.id} group={group} output={result.output} />
        ))}
      </div>
      <footer className={cx(styles.footer, "caption")}>
        Calculated in {Math.round(result.timings.totalMs).toLocaleString("en-US")} ms
      </footer>
    </aside>
  );
}
