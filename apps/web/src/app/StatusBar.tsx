import { CircleAlert, CircleCheck, LoaderCircle, TriangleAlert } from "lucide-react";

import { diagnosticsSummary } from "../features/diagnostics/DiagnosticsPanel.tsx";
import { type BuildState, useBuildStore } from "../stores/build.tsx";
import styles from "./Shell.module.css";

function engineLabel(state: Pick<BuildState, "engineStatus" | "restarts">): string {
  switch (state.engineStatus) {
    case "starting":
      return "Starting engine…";
    case "calculating":
      return "Calculating…";
    case "unavailable":
      return "Engine unavailable";
    case "ready":
      return state.restarts > 0 ? "Engine restarted" : "Engine ready";
  }
}

export function StatusBar() {
  const engineStatus = useBuildStore((s) => s.engineStatus);
  const restarts = useBuildStore((s) => s.restarts);
  const info = useBuildStore((s) => s.engineInfo);
  const diagnostics = useBuildStore((s) => s.build?.result.diagnostics);
  const summary = diagnostics === undefined ? "" : diagnosticsSummary(diagnostics);
  const Icon =
    engineStatus === "unavailable"
      ? CircleAlert
      : engineStatus === "ready"
        ? CircleCheck
        : LoaderCircle;
  return (
    <>
      <span className={styles.statusItem} role="status">
        <Icon size={14} strokeWidth={1.5} aria-hidden="true" />
        {engineLabel({ engineStatus, restarts })}
      </span>
      {summary !== "" && (
        <a href="#diagnostics" className={styles.statusItem}>
          <TriangleAlert size={14} strokeWidth={1.5} aria-hidden="true" />
          {summary}
        </a>
      )}
      {info !== undefined && (
        <span className={styles.statusItem}>
          Tree {info.treeVersion} · PoB {info.pobCommit.slice(0, 8)}
          {info.kind === "mock" && <strong className={styles.mock}>· Mock engine</strong>}
        </span>
      )}
    </>
  );
}
