import { type ReactNode, useEffect, useRef, useState } from "react";

import { Banner } from "../../ui/Banner.tsx";
import type { TreeModel } from "./render/model.ts";
import {
  TreeController,
  TreeUnavailableError,
  type TreeControllerDeps,
} from "./render/TreeController.ts";
import styles from "./TreeCanvas.module.css";
import type { TreeViewStore } from "./treeViewStore.ts";

export interface TreeRenderer {
  destroy(): void;
}

export type CreateTreeRenderer = (deps: TreeControllerDeps) => Promise<TreeRenderer>;

interface TreeCanvasProps {
  readonly model: TreeModel;
  readonly store: TreeViewStore;
  readonly create?: CreateTreeRenderer;
  /** Shown under the error banner when the tree can't be drawn. */
  readonly fallback?: ReactNode;
}

type Phase = "drawing" | "restoring" | "webgl" | "failed";

export const MAX_REBUILD_ATTEMPTS = 3;

export const RESTORE_TIMEOUT_MS = 5000;

const createController: CreateTreeRenderer = (deps) => TreeController.create(deps);

function prefersReducedMotion(): boolean {
  return document.documentElement.dataset.motion === "reduce";
}

export function TreeCanvas({ model, store, create = createController, fallback }: TreeCanvasProps) {
  const host = useRef<HTMLDivElement>(null);
  const failedRebuilds = useRef(0);
  const [generation, setGeneration] = useState(0);
  const [phase, setPhase] = useState<Phase>("drawing");

  useEffect(() => {
    const element = host.current;
    if (element === null) return;
    let disposed = false;
    let renderer: TreeRenderer | undefined;
    let restoreTimer: ReturnType<typeof setTimeout> | undefined;
    const rebuild = () => {
      if (!disposed) setGeneration((g) => g + 1);
    };
    const retry = () => {
      if (disposed) return;
      if (failedRebuilds.current < MAX_REBUILD_ATTEMPTS) {
        failedRebuilds.current += 1;
        rebuild();
      } else setPhase("failed");
    };
    create({
      host: element,
      model,
      store,
      reducedMotion: prefersReducedMotion,
      onContextLost: () => {
        if (disposed) return;
        setPhase("restoring");
        clearTimeout(restoreTimer);
        restoreTimer = setTimeout(retry, RESTORE_TIMEOUT_MS);
      },
      onContextRestored: () => {
        clearTimeout(restoreTimer);
        rebuild();
      },
    }).then(
      (created) => {
        if (disposed) {
          created.destroy();
          return;
        }
        renderer = created;
        failedRebuilds.current = 0;
        setPhase("drawing");
      },
      (error: unknown) => {
        if (disposed) return;
        if (error instanceof TreeUnavailableError) setPhase("webgl");
        else if (generation > 0) retry();
        else setPhase("failed");
      },
    );
    return () => {
      disposed = true;
      clearTimeout(restoreTimer);
      renderer?.destroy();
    };
  }, [model, store, create, generation]);

  if (phase === "webgl" || phase === "failed") {
    return (
      <>
        <Banner tone="error" title="The passive tree can't be drawn">
          {phase === "webgl"
            ? "This browser can't draw the passive tree because WebGL 2 is unavailable."
            : "Something went wrong while drawing the passive tree. Reload to try again."}
        </Banner>
        {fallback}
      </>
    );
  }
  return (
    <div className={styles.frame}>
      <div
        ref={host}
        className={styles.canvas}
        role="application"
        aria-label="Passive tree"
        tabIndex={0}
      />
      {phase === "restoring" && (
        <p role="status" className={styles.overlay}>
          Restoring the tree…
        </p>
      )}
    </div>
  );
}
