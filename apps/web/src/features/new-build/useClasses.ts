import { useEffect, useState } from "react";

import type { ClassInfo } from "../../engine/contract.ts";
import { useBuildStore } from "../../stores/build.tsx";

export type ClassList =
  | { readonly status: "loading" }
  | { readonly status: "ready"; readonly classes: readonly ClassInfo[] }
  | { readonly status: "failed" };

/** Load the class list from the engine, sorted by name. `retry` reloads after a failure. */
export function useClasses(): { readonly list: ClassList; readonly retry: () => void } {
  const listClasses = useBuildStore((s) => s.classes);
  const [attempt, setAttempt] = useState(0);
  const [list, setList] = useState<ClassList>({ status: "loading" });
  useEffect(() => {
    let current = true;
    listClasses().then(
      (classes) => {
        const sorted = classes.toSorted((a, b) => a.name.localeCompare(b.name, "en"));
        if (current) setList({ status: "ready", classes: sorted });
      },
      () => {
        if (current) setList({ status: "failed" });
      },
    );
    return () => {
      current = false;
    };
  }, [listClasses, attempt]);
  return {
    list,
    retry: () => {
      setList({ status: "loading" });
      setAttempt((n) => n + 1);
    },
  };
}
