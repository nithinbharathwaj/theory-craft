import { useCallback, useEffect, useState } from "react";

import { type HistoryResult, loadHistory } from "./loadHistory.ts";

/** The history while it loads, then as loaded, and a function that loads it again. */
export function useHistory(load: typeof loadHistory = loadHistory): {
  readonly result: HistoryResult | undefined;
  readonly retry: () => void;
} {
  const [attempt, setAttempt] = useState(0);
  const [result, setResult] = useState<HistoryResult>();
  useEffect(() => {
    const controller = new AbortController();
    load(fetch, controller.signal).then(setResult, () => {
      if (!controller.signal.aborted) {
        setResult({ status: "failed", reason: "The scores could not be read." });
      }
    });
    return () => {
      controller.abort();
    };
  }, [load, attempt]);
  const retry = useCallback(() => {
    setResult(undefined);
    setAttempt((n) => n + 1);
  }, []);
  return { result, retry };
}
