import { Navigate, useParams, useSearchParams } from "react-router";

import { type LoadedBuild, useBuildStore } from "../../stores/build.tsx";
import { cx } from "../../ui/cx.ts";
import { PageTitle } from "../../ui/PageTitle.tsx";
import type { RowDef } from "../stats/displayStats.ts";
import { StatsSidebar } from "../stats/StatsSidebar.tsx";
import { BreakdownPanel } from "./BreakdownPanel.tsx";
import styles from "./Calcs.module.css";
import { rowCap, rowText, selectedRow } from "./calcsStats.ts";
import { StatIndex } from "./StatIndex.tsx";
import { useBreakdown } from "./useBreakdown.ts";

function Calcs({ build, row }: { readonly build: LoadedBuild; readonly row: RowDef }) {
  const { state, retry } = useBreakdown(build, row.stat);
  const history = useBuildStore((s) => s.kpiHistory.get(build.id));
  const output = build.result.output;
  return (
    <div className={styles.layout}>
      <StatsSidebar result={build.result} history={history ?? {}} />
      <div className={styles.page}>
        <PageTitle documentTitle="Calculations · theory-craft" className={cx(styles.title)}>
          Calculations
        </PageTitle>
        <div className={styles.body}>
          <StatIndex output={output} selected={row.stat} />
          <BreakdownPanel
            key={row.stat}
            label={row.label}
            value={rowText(row, output)}
            raw={output[row.stat]}
            cap={rowCap(row, output)}
            state={state}
            retry={retry}
          />
        </div>
      </div>
    </div>
  );
}

export function CalcsPage() {
  const { buildId } = useParams();
  const [params] = useSearchParams();
  const build = useBuildStore((s) => s.build);
  const row = selectedRow(params.get("stat"));
  if (build === undefined || build.id !== buildId || row === undefined) {
    return <Navigate to="/" replace />;
  }
  return <Calcs build={build} row={row} />;
}
