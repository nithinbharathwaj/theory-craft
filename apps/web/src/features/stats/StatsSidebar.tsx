import { ChevronDown } from "lucide-react";
import { type ReactNode, useId, useRef, useState } from "react";

import type { CalcResult, Diagnostic } from "../../engine/contract.ts";
import { Banner } from "../../ui/Banner.tsx";
import { cx } from "../../ui/cx.ts";
import glass from "../../ui/glass.module.css";
import { Skeleton } from "../../ui/Skeleton.tsx";
import { Tag } from "../../ui/Tag.tsx";
import { useOverflows } from "../../ui/useOverflows.ts";
import { LIMITED_SUPPORT_TEXT } from "../import/LimitedSupportNotice.tsx";
import { KpiGrid } from "./KpiGrid.tsx";
import { StatGroupSection } from "./StatGroupSection.tsx";
import styles from "./StatsSidebar.module.css";
import { STAT_GROUPS, collectWarnings } from "./displayStats.ts";
import type { KpiHistory } from "./kpiHistory.ts";
import type { RowDelta } from "./statDeltas.ts";

interface StatsSidebarProps {
  readonly result: CalcResult | undefined;
  readonly history: KpiHistory;
  readonly preview?: readonly RowDelta[] | undefined;
}

const SKELETON_ROWS = 6;

interface StatsBodyProps {
  readonly id: string;
  readonly open: boolean;
  readonly busy?: boolean;
  readonly children: ReactNode;
}

function StatsBody({ id, open, busy = false, children }: StatsBodyProps) {
  const outer = useRef<HTMLDivElement>(null);
  const inner = useRef<HTMLDivElement>(null);
  const scrolls = useOverflows(outer, inner);
  return (
    <div
      ref={outer}
      id={id}
      className={cx(styles.scroll, !open && styles.collapsed)}
      aria-busy={busy || undefined}
      {...(scrolls ? { role: "region", "aria-label": "Build stats", tabIndex: 0 } : {})}
    >
      <div ref={inner} className={styles.content}>
        {children}
      </div>
    </div>
  );
}

function LoadingStats() {
  return (
    <>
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
    </>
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

export function StatsSidebar({ result, history, preview }: StatsSidebarProps) {
  const [open, setOpen] = useState(false);
  const bodyId = useId();
  return (
    <aside aria-label="Build stats" className={cx(glass.glass, styles.sidebar)}>
      <header className={styles.header}>
        <h2 className={cx(styles.title, styles.wideOnly)}>Stats</h2>
        <h2 className={cx(styles.title, styles.narrowOnly)}>
          <button
            type="button"
            className={styles.toggle}
            aria-expanded={open}
            aria-controls={bodyId}
            onClick={() => {
              setOpen(!open);
            }}
          >
            Stats
            <ChevronDown
              className={styles.chevron}
              size={16}
              strokeWidth={1.5}
              aria-hidden="true"
            />
          </button>
        </h2>
        {result === undefined ? (
          <span className="caption">Calculating…</span>
        ) : (
          <HeaderTags result={result} />
        )}
      </header>
      <StatsBody id={bodyId} open={open} busy={result === undefined}>
        {result === undefined ? (
          <LoadingStats />
        ) : (
          <Stats result={result} history={history} preview={preview} />
        )}
      </StatsBody>
      <footer className={cx(styles.footer, "caption", !open && styles.collapsed)}>
        {result !== undefined && <FooterNote result={result} />}
      </footer>
    </aside>
  );
}

function FooterNote({ result }: { readonly result: CalcResult }) {
  const partial = result.diagnostics.some((d) => d.code === "unsupported-mechanic");
  return (
    <>
      {`Calculated in ${Math.round(result.timings.totalMs).toLocaleString("en-US")} ms`}
      {partial && " · Some stats aren't calculated yet"}
    </>
  );
}

function HeaderTags({ result }: { readonly result: CalcResult }) {
  const unparsed = result.diagnostics.filter((d) => d.code === "unparsed-mod").length;
  return (
    <div className={styles.tags}>
      <LimitedSupport unparsed={unparsed} />
    </div>
  );
}

function untrustworthy(diagnostic: Diagnostic): boolean {
  return diagnostic.code === "non-finite-stat" || diagnostic.severity === "error";
}

function issues(result: CalcResult): string[] {
  const engine = result.diagnostics.filter(untrustworthy).map((d) => d.message);
  return [...new Set([...engine, ...collectWarnings(STAT_GROUPS, result.output)])];
}

interface StatsProps {
  readonly result: CalcResult;
  readonly history: KpiHistory;
  readonly preview: readonly RowDelta[] | undefined;
}

function Stats({ result, history, preview }: StatsProps) {
  const warnings = issues(result);
  const deltas = new Map(preview?.map((delta) => [delta.def, delta]));
  return (
    <>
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
      {STAT_GROUPS.map((group) => (
        <StatGroupSection key={group.id} group={group} output={result.output} deltas={deltas} />
      ))}
    </>
  );
}
