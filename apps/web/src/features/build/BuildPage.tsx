import { useEffect, useState } from "react";
import { Navigate, useParams } from "react-router";

import type { CalcResult, EngineInfo } from "../../engine/contract.ts";
import { BuildNotSavedError, type LoadedBuild, useBuildStore } from "../../stores/build.tsx";
import { BentoGrid } from "../../ui/bento/BentoTile.tsx";
import { Skeleton } from "../../ui/Skeleton.tsx";
import { toast } from "../../ui/toast/toastStore.ts";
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
      <StatsSidebar result={result} history={history} />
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

const NOT_SAVED = "That build isn't saved in this browser.";
const OPEN_FAILED = "That build couldn't be opened.";
const OPEN_FAILED_BODY = "Something went wrong while calculating it. Try again or reload the page.";

function useSavedBuild(buildId: string): "opening" | "gone" {
  const open = useBuildStore((s) => s.build?.id === buildId);
  const openBuild = useBuildStore((s) => s.openBuild);
  const [gone, setGone] = useState<string | undefined>(undefined);
  useEffect(() => {
    if (open) return undefined;
    let current = true;
    openBuild(buildId).catch((err: unknown) => {
      if (!current) return;
      if (err instanceof BuildNotSavedError) toast({ tone: "info", title: NOT_SAVED });
      else toast({ tone: "error", title: OPEN_FAILED, body: OPEN_FAILED_BODY });
      setGone(buildId);
    });
    return () => {
      current = false;
    };
  }, [open, buildId, openBuild]);
  return gone === buildId ? "gone" : "opening";
}

export function OpeningBuild({ buildId }: { readonly buildId: string }) {
  const state = useSavedBuild(buildId);
  if (state === "gone") return <Navigate to="/" replace />;
  return (
    <div className={styles.opening} role="status">
      <Skeleton shape="block" width="100%" height="240px" />
      <span className="visually-hidden">Opening the build…</span>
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
  if (buildId === undefined) return <Navigate to="/" replace />;
  if (build?.id !== buildId) return <OpeningBuild buildId={buildId} />;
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
