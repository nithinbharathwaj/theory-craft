export const ENGINE_LABELS = {
  starting: "Starting engine…",
  calculating: "Calculating…",
  unavailable: "Engine unavailable",
  ready: "Engine ready",
  restarted: "Engine restarted",
} as const;

export const SETTLED_ENGINE_LABELS: readonly string[] = [
  ENGINE_LABELS.ready,
  ENGINE_LABELS.unavailable,
  ENGINE_LABELS.restarted,
];
