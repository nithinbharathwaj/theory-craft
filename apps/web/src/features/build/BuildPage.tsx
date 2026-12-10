import { Navigate, useParams } from "react-router";

import { useBuildStore } from "../../stores/build.tsx";
import { PageTitle } from "../../ui/PageTitle.tsx";
import { DiagnosticsPanel } from "../diagnostics/DiagnosticsPanel.tsx";
import { StatsSidebar } from "../stats/StatsSidebar.tsx";
import styles from "./BuildPage.module.css";

export function BuildPage() {
  const { buildId } = useParams();
  const build = useBuildStore((s) => s.build);
  const mock = useBuildStore((s) => s.engineInfo?.kind === "mock");
  const history = useBuildStore((s) =>
    buildId === undefined ? undefined : s.kpiHistory.get(buildId),
  );
  if (build === undefined || build.id !== buildId) return <Navigate to="/" replace />;
  return (
    <div className={styles.layout}>
      <StatsSidebar key={build.id} result={build.result} mock={mock} history={history ?? {}} />
      <div className={styles.content}>
        <PageTitle className="display-title" documentTitle="Build · theory-craft">
          Build overview
        </PageTitle>
        <DiagnosticsPanel diagnostics={build.result.diagnostics} />
      </div>
    </div>
  );
}
