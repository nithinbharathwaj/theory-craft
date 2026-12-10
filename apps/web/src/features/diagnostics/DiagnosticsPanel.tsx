import { CircleAlert, CircleCheck, Info, TriangleAlert } from "lucide-react";

import type { Diagnostic } from "../../engine/contract.ts";
import { cx } from "../../ui/cx.ts";
import styles from "./DiagnosticsPanel.module.css";

type Severity = Diagnostic["severity"];

const GROUPS: readonly { severity: Severity; title: string; word: string }[] = [
  { severity: "error", title: "Errors", word: "Error" },
  { severity: "warning", title: "Warnings", word: "Warning" },
  { severity: "info", title: "Notes", word: "Note" },
];

const ICONS = { error: CircleAlert, warning: TriangleAlert, info: Info } as const;

const plural = (n: number, one: string, many: string) => `${String(n)} ${n === 1 ? one : many}`;

export function diagnosticsSummary(diagnostics: readonly Diagnostic[]): string {
  const count = (severity: Severity) => diagnostics.filter((d) => d.severity === severity).length;
  const parts = [
    [count("error"), "error", "errors"],
    [count("warning"), "warning", "warnings"],
    [count("info"), "note", "notes"],
  ] as const;
  return parts
    .filter(([n]) => n > 0)
    .map(([n, one, many]) => plural(n, one, many))
    .join(" · ");
}

export function DiagnosticsPanel({ diagnostics }: { readonly diagnostics: readonly Diagnostic[] }) {
  const summary = diagnosticsSummary(diagnostics);
  return (
    <section id="diagnostics" aria-labelledby="diagnostics-title" className={styles.panel}>
      <header className={styles.header}>
        <h2 id="diagnostics-title" className="display-small">
          Diagnostics
        </h2>
        {summary !== "" && <p className="caption">{summary}</p>}
      </header>
      {diagnostics.length === 0 ? (
        <div className={styles.empty}>
          <CircleCheck
            className={styles.emptyIcon}
            size={32}
            strokeWidth={1.5}
            aria-hidden="true"
          />
          <h3 className="display-small">No problems found</h3>
          <p>Every modifier and mechanic in this build is calculated.</p>
        </div>
      ) : (
        GROUPS.map(({ severity, title, word }) => {
          const rows = diagnostics.filter((d) => d.severity === severity);
          if (rows.length === 0) return null;
          const Icon = ICONS[severity];
          return (
            <section
              key={severity}
              aria-labelledby={`diagnostics-${severity}`}
              className={styles.group}
            >
              <h3 id={`diagnostics-${severity}`} className="overline">
                {title}
              </h3>
              <ul className={styles.list}>
                {rows.map((d) => (
                  <li key={`${d.code}:${d.message}`} className={styles.row}>
                    <Icon
                      className={cx(styles.icon, styles[severity])}
                      size={16}
                      strokeWidth={1.5}
                      aria-hidden="true"
                    />
                    <span className="visually-hidden">{word}: </span>
                    <div className={styles.text}>
                      <p>{d.message}</p>
                      <p className="caption">
                        {d.source !== undefined && <span>{d.source} · </span>}
                        <code className={styles.code}>{d.code}</code>
                      </p>
                    </div>
                  </li>
                ))}
              </ul>
            </section>
          );
        })
      )}
    </section>
  );
}
