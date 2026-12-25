import { REPO_URL } from "../../lib/project.ts";
import { type History, parseHistory } from "./history.ts";

/** Where the nightly scoreboard job appends each score: `history.jsonl` on the `scoreboard` branch. */
export const HISTORY_URL = REPO_URL.replace(
  "https://github.com/",
  "https://raw.githubusercontent.com/",
).concat("/scoreboard/history.jsonl");

/** The history as loaded: its scores, none published yet, or why it could not be loaded. */
export type HistoryResult =
  | { readonly status: "ready"; readonly history: History }
  | { readonly status: "none" }
  | { readonly status: "failed"; readonly reason: string };

/** Fetches and parses the scoreboard history; a missing file means no score is published yet. */
export async function loadHistory(
  fetchFn: typeof fetch = fetch,
  signal?: AbortSignal,
): Promise<HistoryResult> {
  let response: Response;
  try {
    response = await fetchFn(HISTORY_URL, { cache: "no-cache", ...(signal && { signal }) });
  } catch (error) {
    if (signal?.aborted === true) throw error;
    return { status: "failed", reason: "The network request failed." };
  }
  if (response.status === 404) return { status: "none" };
  if (!response.ok) {
    return { status: "failed", reason: `GitHub answered ${String(response.status)}.` };
  }
  let text: string;
  try {
    text = await response.text();
  } catch (error) {
    if (signal?.aborted === true) throw error;
    return { status: "failed", reason: "The download was interrupted." };
  }
  const history = parseHistory(text);
  return history.scores.length === 0 ? { status: "none" } : { status: "ready", history };
}
