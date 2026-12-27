import { useEffect, useRef, useState } from "react";

import { Banner } from "../../ui/Banner.tsx";
import type { TreeModel } from "./render/model.ts";
import { TreeController, TreeUnavailableError } from "./render/TreeController.ts";
import styles from "./TreeCanvas.module.css";

interface TreeCanvasProps {
  readonly model: TreeModel;
  readonly allocated: ReadonlySet<number>;
}

type Failure = "webgl" | "other";

function prefersReducedMotion(): boolean {
  return document.documentElement.dataset.motion === "reduce";
}

export function TreeCanvas({ model, allocated }: TreeCanvasProps) {
  const host = useRef<HTMLDivElement>(null);
  const controller = useRef<TreeController | undefined>(undefined);
  const latest = useRef(allocated);
  const [failure, setFailure] = useState<Failure>();

  useEffect(() => {
    const element = host.current;
    if (element === null) return;
    let disposed = false;
    TreeController.create({
      host: element,
      model,
      allocated: latest.current,
      reducedMotion: prefersReducedMotion,
    }).then(
      (created) => {
        if (disposed) {
          created.destroy();
          return;
        }
        created.setAllocated(latest.current);
        controller.current = created;
      },
      (error: unknown) => {
        if (!disposed) setFailure(error instanceof TreeUnavailableError ? "webgl" : "other");
      },
    );
    return () => {
      disposed = true;
      controller.current?.destroy();
      controller.current = undefined;
    };
  }, [model]);

  useEffect(() => {
    latest.current = allocated;
    controller.current?.setAllocated(allocated);
  }, [allocated]);

  if (failure !== undefined) {
    return (
      <Banner tone="error" title="The passive tree can't be drawn">
        {failure === "webgl"
          ? "This browser can't draw the passive tree because WebGL 2 is unavailable."
          : "Something went wrong while drawing the passive tree. Reload to try again."}
      </Banner>
    );
  }
  return (
    <div
      ref={host}
      className={styles.canvas}
      role="application"
      aria-label="Passive tree"
      tabIndex={0}
    />
  );
}
