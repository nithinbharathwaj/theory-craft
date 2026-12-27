import { useEffect, useState } from "react";

import type { ItemRead } from "../../engine/contract.ts";
import { EngineError } from "../../engine/EngineError.ts";
import { useBuildStore } from "../../stores/build.tsx";

export type ReadsState =
  | { readonly kind: "loading" }
  | { readonly kind: "ready"; readonly reads: ReadonlyMap<string, ItemRead> }
  | { readonly kind: "failed" };

const LOADING: ReadsState = { kind: "loading" };
const SEPARATOR = "\u0000";

export function useItemReads(texts: readonly string[]): ReadsState {
  const readItems = useBuildStore((s) => s.readItems);
  const key = [...new Set(texts)].join(SEPARATOR);
  const [done, setDone] = useState<{ readonly key: string; readonly state: ReadsState }>();
  useEffect(() => {
    const unique = key === "" ? [] : key.split(SEPARATOR);
    let current = true;
    readItems(unique).then(
      (reads) => {
        const byText = new Map<string, ItemRead>();
        unique.forEach((text, index) => {
          const read = reads[index];
          if (read !== undefined) byText.set(text, read);
        });
        if (current) setDone({ key, state: { kind: "ready", reads: byText } });
      },
      (err: unknown) => {
        if (!(err instanceof EngineError)) globalThis.reportError(err);
        if (current) setDone({ key, state: { kind: "failed" } });
      },
    );
    return () => {
      current = false;
    };
  }, [key, readItems]);
  return done?.key === key ? done.state : LOADING;
}
