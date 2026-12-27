import { useEffect, useId, useState } from "react";

import type { ClassInfo } from "../../engine/contract.ts";
import { type LoadedBuild, useBuildStore } from "../../stores/build.tsx";
import styles from "./AscendancySelect.module.css";
import { isExpectedTreeEditFailure } from "./treeEditErrors.ts";

interface Character {
  readonly build: LoadedBuild;
  readonly chosen: ClassInfo;
  readonly ascendancy: string | null;
}

interface AscendancySelectProps {
  readonly build: LoadedBuild;
  readonly onFailure: (error: unknown) => void;
}

export function AscendancySelect({ build, onFailure }: AscendancySelectProps) {
  const selectId = useId();
  const specClass = useBuildStore((s) => s.specClass);
  const classes = useBuildStore((s) => s.classes);
  const setAscendancy = useBuildStore((s) => s.setAscendancy);
  const open = useBuildStore((s) => s.build === build);
  const [character, setCharacter] = useState<Character | undefined>(undefined);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    if (!open) return;
    let current = true;
    Promise.all([specClass(build.id), classes()]).then(
      ([spec, all]) => {
        const chosen = all.find((c) => c.id === spec.classId);
        if (current && chosen !== undefined) {
          setCharacter({ build, chosen, ascendancy: spec.ascendancy });
        }
      },
      (error: unknown) => {
        if (!isExpectedTreeEditFailure(error)) globalThis.reportError(error);
      },
    );
    return () => {
      current = false;
    };
  }, [build, open, specClass, classes]);

  if (!open || character === undefined) return null;
  const { chosen, ascendancy } = character;
  const change = (next: string) => {
    setBusy(true);
    setAscendancy(build.id, next === "" ? null : next)
      .catch(onFailure)
      .finally(() => {
        setBusy(false);
      });
  };
  return (
    <div className={styles.character}>
      <span className={styles.className}>{chosen.name}</span>
      <label htmlFor={selectId} className="visually-hidden">
        Ascendancy
      </label>
      <select
        id={selectId}
        className={styles.select}
        value={ascendancy ?? ""}
        disabled={busy || character.build !== build}
        onChange={(event) => {
          change(event.target.value);
        }}
      >
        <option value="">No ascendancy</option>
        {chosen.ascendancies.map((a) => (
          <option key={a.internalId} value={a.internalId}>
            {a.name}
          </option>
        ))}
      </select>
    </div>
  );
}
