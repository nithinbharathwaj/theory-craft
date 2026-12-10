import { CircleCheck, TriangleAlert } from "lucide-react";
import { useEffect, useId, useRef, useState } from "react";

import type { CalcResult, EngineInfo } from "../../engine/contract.ts";
import { BentoTile } from "../../ui/bento/BentoTile.tsx";
import { cx } from "../../ui/cx.ts";
import { DiagnosticsList, diagnosticsSummary } from "../diagnostics/DiagnosticsPanel.tsx";
import styles from "./BuildOverview.module.css";

interface DiagnosticsTileProps {
  readonly result: CalcResult | undefined;
  readonly engine: EngineInfo["kind"] | undefined;
}

function engineName(engine: EngineInfo["kind"] | undefined): string | undefined {
  if (engine === undefined) return undefined;
  return engine === "mock" ? "Mock engine" : "WASM engine";
}

const TARGET = "#diagnostics";

function useRevealOnLink(enabled: boolean, reveal: () => void): void {
  useEffect(() => {
    if (!enabled) return undefined;
    if (window.location.hash === TARGET) reveal();
    const onHash = () => {
      if (window.location.hash === TARGET) reveal();
    };
    const onClick = (event: MouseEvent) => {
      if (event.target instanceof Element && event.target.closest(`a[href="${TARGET}"]`) !== null) {
        reveal();
      }
    };
    window.addEventListener("hashchange", onHash);
    document.addEventListener("click", onClick);
    return () => {
      window.removeEventListener("hashchange", onHash);
      document.removeEventListener("click", onClick);
    };
  }, [enabled, reveal]);
}

export function DiagnosticsTile({ result, engine }: DiagnosticsTileProps) {
  const [open, setOpen] = useState(false);
  const [focusRequests, setFocusRequests] = useState(0);
  const list = useRef<HTMLDivElement>(null);
  const listId = useId();
  const diagnostics = result?.diagnostics ?? [];
  const [reveal] = useState(() => () => {
    setOpen(true);
    setFocusRequests((n) => n + 1);
  });
  useRevealOnLink(diagnostics.length > 0, reveal);
  useEffect(() => {
    if (focusRequests > 0) list.current?.focus();
  }, [focusRequests]);
  const summary = diagnosticsSummary(diagnostics);
  const first = diagnostics[0];
  const timing =
    result === undefined
      ? undefined
      : `Calculated in ${Math.round(result.timings.totalMs).toLocaleString("en-US")} ms`;
  const caption = [timing, engineName(engine)].filter((part) => part !== undefined).join(" · ");
  return (
    <BentoTile
      span="half"
      title="Diagnostics"
      id="diagnostics"
      spot
      loading={result === undefined}
      aside={<span className="caption">{summary === "" ? "0 problems" : summary}</span>}
    >
      <div className={styles.verdictRow}>
        <span className={cx(styles.emblem, first !== undefined && styles.emblemWarning)}>
          {first === undefined ? (
            <CircleCheck size={22} strokeWidth={1.5} aria-hidden="true" />
          ) : (
            <TriangleAlert size={22} strokeWidth={1.5} aria-hidden="true" />
          )}
        </span>
        <div className={styles.verdictText}>
          <h3 className={styles.verdictTitle}>
            {first === undefined ? "No problems found" : summary}
          </h3>
          <p className={styles.firstMessage}>
            {first === undefined
              ? "Every modifier and mechanic in this build is calculated."
              : first.message}
          </p>
          <p className="caption">{caption}</p>
        </div>
        {first !== undefined && (
          <button
            type="button"
            className={styles.textLink}
            aria-expanded={open}
            aria-controls={listId}
            onClick={() => {
              setOpen(!open);
            }}
          >
            {open ? "Hide" : "View all"}
          </button>
        )}
      </div>
      {first !== undefined && (
        <div
          ref={list}
          id={listId}
          hidden={!open}
          tabIndex={-1}
          role="group"
          aria-label="All diagnostics"
          className={styles.diagnosticsList}
        >
          <DiagnosticsList diagnostics={diagnostics} />
        </div>
      )}
    </BentoTile>
  );
}
