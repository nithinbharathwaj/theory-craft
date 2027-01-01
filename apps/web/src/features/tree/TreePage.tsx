import { useEffect, useState } from "react";
import { Navigate, useParams } from "react-router";

import { type LoadedBuild, useBuildStore } from "../../stores/build.tsx";
import { Banner } from "../../ui/Banner.tsx";
import { Button } from "../../ui/Button.tsx";
import { PageTitle } from "../../ui/PageTitle.tsx";
import type { KpiHistory } from "../stats/kpiHistory.ts";
import { StatsSidebar } from "../stats/StatsSidebar.tsx";
import { AllocatedNodeList } from "./AllocatedNodeList.tsx";
import type { TreeModel } from "./render/model.ts";
import { type CreateTreeRenderer, TreeCanvas } from "./TreeCanvas.tsx";
import styles from "./TreePage.module.css";
import { createTreeViewStore } from "./treeViewStore.ts";

type TreeLoad =
  | { readonly status: "loading" }
  | { readonly status: "ready"; readonly model: TreeModel }
  | { readonly status: "failed" };

const NONE: ReadonlySet<number> = new Set();

function useTreeModel(): { readonly load: TreeLoad; readonly retry: () => void } {
  const loadTree = useBuildStore((s) => s.tree);
  const [attempt, setAttempt] = useState(0);
  const [load, setLoad] = useState<TreeLoad>({ status: "loading" });
  useEffect(() => {
    let current = true;
    loadTree().then(
      (model) => {
        if (current) setLoad({ status: "ready", model });
      },
      () => {
        if (current) setLoad({ status: "failed" });
      },
    );
    return () => {
      current = false;
    };
  }, [loadTree, attempt]);
  return {
    load,
    retry: () => {
      setLoad({ status: "loading" });
      setAttempt((n) => n + 1);
    },
  };
}

interface TreeScreenProps {
  readonly build: LoadedBuild;
  readonly history: KpiHistory;
  readonly create?: CreateTreeRenderer;
}

/** The stats sidebar and passive tree of `build`; imported builds draw nothing allocated yet. */
export function TreeScreen({ build, history, create }: TreeScreenProps) {
  const allocated = build.origin === "new" ? build.allocated : NONE;
  const [store] = useState(() => createTreeViewStore(allocated));
  const { load, retry } = useTreeModel();
  useEffect(() => {
    store.getState().setAllocated(allocated);
  }, [store, allocated]);
  return (
    <div className={styles.layout}>
      <StatsSidebar result={build.result} history={history} />
      <div className={styles.stage}>
        <PageTitle className="visually-hidden" documentTitle="Passive tree · theory-craft">
          Passive tree
        </PageTitle>
        {load.status === "loading" && (
          <p role="status" className={styles.loading}>
            Drawing the passive tree…
          </p>
        )}
        {load.status === "failed" && (
          <div className={styles.hud}>
            <Banner
              tone="error"
              title="The passive tree data couldn't be loaded. Reload to try again."
              alert
              actions={<Button onClick={retry}>Reload</Button>}
            />
          </div>
        )}
        {load.status === "ready" && (
          <>
            <TreeCanvas
              model={load.model}
              store={store}
              {...(create === undefined ? {} : { create })}
              fallback={<AllocatedNodeList model={load.model} allocated={allocated} />}
            />
            {build.origin === "import" && (
              <div className={styles.hud}>
                <Banner
                  tone="info"
                  title="Allocated passives of imported builds show in a later version."
                />
              </div>
            )}
          </>
        )}
      </div>
    </div>
  );
}

/** Route element of `/b/:buildId/tree`; redirects to `/` unless that build is the open one. */
export function TreePage() {
  const { buildId } = useParams();
  const build = useBuildStore((s) => s.build);
  const history = useBuildStore((s) =>
    buildId === undefined ? undefined : s.kpiHistory.get(buildId),
  );
  if (build === undefined || build.id !== buildId) return <Navigate to="/" replace />;
  return <TreeScreen key={build.id} build={build} history={history ?? {}} />;
}
