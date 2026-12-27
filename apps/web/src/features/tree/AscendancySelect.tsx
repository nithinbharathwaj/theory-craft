import { useEffect, useState } from "react";

import type { ClassInfo } from "../../engine/contract.ts";
import { type LoadedBuild, useBuildStore } from "../../stores/build.tsx";
import { Select } from "../../ui/Select.tsx";
import styles from "./AscendancySelect.module.css";

interface Character {
  readonly build: LoadedBuild;
  readonly chosen: ClassInfo;
  readonly ascendancy: string | null;
}

export type AscendancyFailure = "load" | "change";

interface AscendancySelectProps {
  readonly build: LoadedBuild;
  readonly onFailure: (failure: AscendancyFailure, error: unknown) => void;
}

const NONE = "";

export function AscendancySelect({ build, onFailure }: AscendancySelectProps) {
  const treeSpec = useBuildStore((s) => s.treeSpec);
  const classes = useBuildStore((s) => s.classes);
  const setAscendancy = useBuildStore((s) => s.setAscendancy);
  const open = useBuildStore((s) => s.build === build);
  const [character, setCharacter] = useState<Character | undefined>(undefined);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    if (!open) return;
    let current = true;
    Promise.all([treeSpec(build.id), classes()]).then(
      ([spec, all]) => {
        const chosen = all.find((c) => c.id === spec.classId);
        if (current && chosen !== undefined) {
          setCharacter({ build, chosen, ascendancy: spec.ascendancy });
        }
      },
      (error: unknown) => {
        if (current) onFailure("load", error);
      },
    );
    return () => {
      current = false;
    };
  }, [build, open, treeSpec, classes, onFailure]);

  if (!open || character === undefined) return null;
  const { chosen, ascendancy } = character;
  const change = (next: string) => {
    setBusy(true);
    setAscendancy(build.id, next === NONE ? null : next)
      .catch((error: unknown) => {
        onFailure("change", error);
      })
      .finally(() => {
        setBusy(false);
      });
  };
  return (
    <div className={styles.character}>
      <span className={styles.className}>{chosen.name}</span>
      <Select
        label="Ascendancy"
        value={ascendancy ?? NONE}
        options={[
          { value: NONE, label: "No ascendancy" },
          ...chosen.ascendancies.map((a) => ({ value: a.internalId, label: a.name })),
        ]}
        busy={busy || character.build !== build}
        onChange={change}
      />
    </div>
  );
}
