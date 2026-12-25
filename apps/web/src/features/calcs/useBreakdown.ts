import { useEffect, useState } from "react";

import type { Breakdown, NumericOutputKey } from "../../engine/contract.ts";
import { type LoadedBuild, useBuildStore } from "../../stores/build.tsx";

export type BreakdownState =
  | { readonly status: "loading" }
  | { readonly status: "ready"; readonly breakdown: Breakdown }
  | { readonly status: "error"; readonly error: unknown };

interface Settled {
  readonly build: LoadedBuild;
  readonly stat: NumericOutputKey;
  readonly attempt: number;
  readonly state: BreakdownState;
}

const LOADING: BreakdownState = { status: "loading" };

/** Explain `stat` of `build` through the engine, with a `retry` for a failed breakdown. */
export function useBreakdown(
  build: LoadedBuild,
  stat: NumericOutputKey,
): { readonly state: BreakdownState; readonly retry: () => void } {
  const explain = useBuildStore((s) => s.explain);
  const [attempt, setAttempt] = useState(0);
  const [settled, setSettled] = useState<Settled | undefined>(undefined);
  useEffect(() => {
    let live = true;
    const settle = (state: BreakdownState) => {
      if (live) setSettled({ build, stat, attempt, state });
    };
    explain(build, stat).then(
      (breakdown) => {
        settle({ status: "ready", breakdown });
      },
      (error: unknown) => {
        settle({ status: "error", error });
      },
    );
    return () => {
      live = false;
    };
  }, [explain, build, stat, attempt]);
  const current =
    settled?.build === build && settled.stat === stat && settled.attempt === attempt
      ? settled.state
      : LOADING;
  return {
    state: current,
    retry: () => {
      setAttempt((n) => n + 1);
    },
  };
}
