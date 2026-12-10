import { Navigate, useParams } from "react-router";

import type { CalcResult, EngineInfo } from "../../engine/contract.ts";
import { type LoadedBuild, useBuildStore } from "../../stores/build.tsx";
import { BentoGrid } from "../../ui/bento/BentoTile.tsx";
import { cx } from "../../ui/cx.ts";
import type { KpiHistory } from "../stats/kpiHistory.ts";
import { StatsSidebar } from "../stats/StatsSidebar.tsx";
import styles from "./BuildPage.module.css";
import { ComingNextTile } from "./ComingNextTile.tsx";
import { DiagnosticsTile } from "./DiagnosticsTile.tsx";
import { IdentityTile } from "./IdentityTile.tsx";
import { ResistancesTile } from "./ResistancesTile.tsx";
import { AttributesTile, DefencesTile, PoolsTile } from "./StatTiles.tsx";

interface BuildOverviewProps {
  readonly build: LoadedBuild;
  readonly result: CalcResult | undefined;
  readonly engine: EngineInfo["kind"] | undefined;
  readonly history: KpiHistory;
}

export function BuildOverview({ build, result, engine, history }: BuildOverviewProps) {
  const output = result?.output;
  return (
    <div className={styles.layout}>
      <StatsSidebar
        className={cx(styles.sidebar)}
        result={result}
        mock={engine === "mock"}
        history={history}
      />
      <div className={styles.content}>
        <BentoGrid>
          <IdentityTile build={build} />
          <PoolsTile output={output} history={history} />
          <ResistancesTile output={output} />
          <AttributesTile output={output} />
          <DefencesTile output={output} />
          <DiagnosticsTile result={result} engine={engine} />
          <ComingNextTile />
        </BentoGrid>
      </div>
    </div>
  );
}

export function BuildPage() {
  const { buildId } = useParams();
  const build = useBuildStore((s) => s.build);
  const engine = useBuildStore((s) => s.engineInfo?.kind);
  const history = useBuildStore((s) =>
    buildId === undefined ? undefined : s.kpiHistory.get(buildId),
  );
  if (build === undefined || build.id !== buildId) return <Navigate to="/" replace />;
  return (
    <BuildOverview
      key={build.id}
      build={build}
      result={build.result}
      engine={engine}
      history={history ?? {}}
    />
  );
}
