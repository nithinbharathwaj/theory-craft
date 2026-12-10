import { Plus } from "lucide-react";
import { type CSSProperties, useState } from "react";

import type { ClassInfo } from "../../engine/contract.ts";
import { useClassArt } from "../../ui/art/artStore.tsx";
import { ClassMedallion } from "../../ui/art/ClassMedallion.tsx";
import { cx } from "../../ui/cx.ts";
import styles from "./StartPage.module.css";

interface Settled {
  readonly loaded: number;
  readonly failed: boolean;
}

export function MedallionStack({
  classes,
}: {
  readonly classes: readonly ClassInfo[] | undefined;
}) {
  const art = useClassArt();
  const [settled, setSettled] = useState<Settled>({ loaded: 0, failed: false });
  const subjects = (classes ?? []).map((c) => ({ kind: "class", name: c.name }) as const);
  const available =
    art !== undefined &&
    subjects.length > 0 &&
    subjects.every((subject) => art.artSource("medallion", subject) !== undefined);
  const loading = available && !settled.failed;
  const shown = loading && settled.loaded === subjects.length;
  const settle = (ok: boolean) => {
    setSettled((prev) => (ok ? { ...prev, loaded: prev.loaded + 1 } : { ...prev, failed: true }));
  };
  return (
    <>
      {!shown && (
        <span className={styles.tile} aria-hidden="true">
          <Plus size={24} strokeWidth={1.75} />
        </span>
      )}
      {loading && (
        <span className={cx(styles.stack, !shown && styles.pending)} aria-hidden="true">
          {subjects.map((subject, index) => {
            const slot: CSSProperties & Record<"--i", number> = { "--i": index };
            return (
              <span key={subject.name} className={styles.slot} style={slot}>
                <ClassMedallion subject={subject} size="stack" onSettled={settle} />
              </span>
            );
          })}
        </span>
      )}
    </>
  );
}
