import { CircleAlert, CircleCheck, LoaderCircle, TriangleAlert, WifiOff } from "lucide-react";

import { diagnosticsSummary } from "../features/diagnostics/DiagnosticsPanel.tsx";
import { type BuildState, useBuildStore } from "../stores/build.tsx";
import styles from "./Shell.module.css";
import { ENGINE_LABELS } from "./engineLabels.ts";
import { useOnline } from "./useOnline.ts";

function engineLabel(state: Pick<BuildState, "engineStatus" | "restarts">): string {
  switch (state.engineStatus) {
    case "starting":
      return ENGINE_LABELS.starting;
    case "calculating":
      return ENGINE_LABELS.calculating;
    case "unavailable":
      return ENGINE_LABELS.unavailable;
    case "ready":
      return state.restarts > 0 ? ENGINE_LABELS.restarted : ENGINE_LABELS.ready;
  }
}

export function StatusBar() {
  const engineStatus = useBuildStore((s) => s.engineStatus);
  const restarts = useBuildStore((s) => s.restarts);
  const info = useBuildStore((s) => s.engineInfo);
  const diagnostics = useBuildStore((s) => s.build?.result.diagnostics);
  const online = useOnline();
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
      {!online && (
        <span className={styles.statusItem}>
          <WifiOff size={14} strokeWidth={1.5} aria-hidden="true" />
          Offline
        </span>
      )}
      {info !== undefined && (
        <span className={styles.statusItem}>
          Tree {info.treeVersion} · PoB {info.pobCommit.slice(0, 8)}
        </span>
      )}
    </>
  );
}
