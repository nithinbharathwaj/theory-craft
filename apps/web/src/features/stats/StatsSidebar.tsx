import { TriangleAlert } from "lucide-react";
import { useId, useState } from "react";

import type { CalcResult } from "../../engine/contract.ts";
import { Banner } from "../../ui/Banner.tsx";
import { cx } from "../../ui/cx.ts";
import glass from "../../ui/glass.module.css";
import { Skeleton } from "../../ui/Skeleton.tsx";
import { Tag } from "../../ui/Tag.tsx";
import { LIMITED_SUPPORT_TEXT } from "../import/LimitedSupportNotice.tsx";
import { KpiGrid } from "./KpiGrid.tsx";
import { StatGroupSection, collectWarnings } from "./StatGroupSection.tsx";
import styles from "./StatsSidebar.module.css";
import { M1_STAT_GROUPS } from "./displayStats.ts";
import type { KpiHistory } from "./kpiHistory.ts";

interface StatsSidebarProps {
  readonly className?: string;
  readonly result: CalcResult | undefined;
  readonly mock: boolean;
  readonly history: KpiHistory;
}

const SKELETON_ROWS = 6;

function LoadingStats() {
  return (
    <div
      className={styles.scroll}
      aria-busy="true"
      role="region"
      aria-label="Build stats"
      tabIndex={0}
    >
      <span className="visually-hidden">Loading build stats</span>
      <div className={cx(styles.skeletonKpis, styles.kpis)}>
        {(["life", "es", "mana", "spirit"] as const).map((key) => (
          <div key={key} className={styles.skeletonKpi}>
            <Skeleton shape="line" width="60%" />
            <Skeleton shape="block" width="64px" height="28px" />
          </div>
        ))}
      </div>
      <div>
        {Array.from({ length: SKELETON_ROWS }, (_, row) => (
          <div key={row} className={styles.skeletonRow}>
            <Skeleton shape="line" width={`${String(90 - (row % 3) * 15)}%`} />
            <Skeleton shape="line" width="48px" />
          </div>
        ))}
      </div>
    </div>
  );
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

export function StatsSidebar({ className, result, mock, history }: StatsSidebarProps) {
  return (
    <aside aria-label="Build stats" className={cx(glass.glass, styles.sidebar, className)}>
      <header className={styles.header}>
        <h2 className={styles.title}>Stats</h2>
        {result === undefined ? (
          <span className="caption">Calculating…</span>
        ) : (
          <HeaderTags mock={mock} result={result} />
        )}
      </header>
      {result === undefined ? <LoadingStats /> : <Stats result={result} history={history} />}
      <footer className={cx(styles.footer, "caption")}>
        {result !== undefined &&
          `Calculated in ${Math.round(result.timings.totalMs).toLocaleString("en-US")} ms`}
      </footer>
    </aside>
  );
}

function HeaderTags({ mock, result }: { readonly mock: boolean; readonly result: CalcResult }) {
  const unparsed = result.diagnostics.filter((d) => d.code === "unparsed-mod").length;
  return (
    <div className={styles.tags}>
      {mock && (
        <Tag tone="warning">
          <TriangleAlert size={12} strokeWidth={1.5} aria-hidden="true" />
          Mock engine
        </Tag>
      )}
      <LimitedSupport unparsed={unparsed} />
    </div>
  );
}

function Stats({ result, history }: { readonly result: CalcResult; readonly history: KpiHistory }) {
  const warnings = collectWarnings(M1_STAT_GROUPS, result.output);
  return (
    <div className={styles.scroll} role="region" aria-label="Build stats" tabIndex={0}>
      <KpiGrid output={result.output} history={history} className={cx(styles.kpis)} />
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
  );
}
