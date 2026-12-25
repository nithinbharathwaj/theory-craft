import { describe, expect, it, vi } from "vitest";

import { HISTORY_URL, loadHistory } from "./loadHistory.ts";
import { scoreLine } from "./testScores.ts";

function answering(status: number, body = ""): typeof fetch {
  return vi.fn<typeof fetch>(() => Promise.resolve(new Response(body, { status })));
}

describe("loadHistory", () => {
  it("fetches history.jsonl from the scoreboard branch", async () => {
    const fetchFn = answering(200, `${scoreLine("a", [["oracle", "L4", 1, 2]])}\n`);

    const result = await loadHistory(fetchFn);

    expect(HISTORY_URL).toBe(
      "https://raw.githubusercontent.com/nithinbharathwaj/theory-craft/scoreboard/history.jsonl",
    );
    expect(fetchFn).toHaveBeenCalledWith(HISTORY_URL, { cache: "no-cache" });
    expect(result.status === "ready" && result.history.scores.length).toBe(1);
  });

  it("reports no scores for a missing file or one without a score", async () => {
    await expect(loadHistory(answering(404))).resolves.toEqual({ status: "none" });
    await expect(loadHistory(answering(200, "\n"))).resolves.toEqual({ status: "none" });
  });

  it("fails when the body download breaks off", async () => {
    const body = new ReadableStream<Uint8Array>({
      start(controller) {
        controller.error(new TypeError("connection reset"));
      },
    });
    const fetchFn = vi.fn<typeof fetch>(() => Promise.resolve(new Response(body)));

    await expect(loadHistory(fetchFn)).resolves.toEqual({
      status: "failed",
      reason: "The download was interrupted.",
    });
  });

  it("fails on another status or a network error", async () => {
    await expect(loadHistory(answering(503))).resolves.toEqual({
      status: "failed",
      reason: "GitHub answered 503.",
    });
    const offline = vi.fn<typeof fetch>(() => Promise.reject(new TypeError("offline")));
    await expect(loadHistory(offline)).resolves.toEqual({
      status: "failed",
      reason: "The network request failed.",
    });
  });
});
