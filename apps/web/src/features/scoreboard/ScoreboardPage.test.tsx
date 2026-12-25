import { fireEvent, render, screen } from "@testing-library/react";
import { MemoryRouter } from "react-router";
import { describe, expect, it, vi } from "vitest";

import { parseHistory } from "./history.ts";
import type { HistoryResult, loadHistory } from "./loadHistory.ts";
import { ScoreboardPage } from "./ScoreboardPage.tsx";
import { scoreLine } from "./testScores.ts";

function renderWith(...results: HistoryResult[]) {
  const load = vi.fn<typeof loadHistory>();
  for (const result of results) load.mockResolvedValueOnce(result);
  render(
    <MemoryRouter>
      <ScoreboardPage load={load} />
    </MemoryRouter>,
  );
  return load;
}

const history = parseHistory(
  [
    scoreLine("a", [["oracle", "L4", 1, 4]]),
    scoreLine("b", [
      ["oracle", "L4", 3, 4],
      ["parser", "L4", 2, 2],
    ]),
  ].join("\n"),
);

describe("ScoreboardPage", () => {
  it("charts each mode and level with its latest share of fully matching items", async () => {
    renderWith({ status: "ready", history });

    const oracle = await screen.findByRole("region", { name: "Oracle · L4" });
    expect(oracle).toHaveTextContent("75% of 4 items fully match in the latest score");
    expect(
      screen.getByRole("img", {
        name: /^Oracle · L4, items passing by score: aaaaaaaa 25%, bbbbbbbb 75%$/,
      }),
    ).toBeInTheDocument();
    expect(screen.getByRole("region", { name: "Parser · L4" })).toHaveTextContent("100% of 2");
    const rows = screen.getAllByRole("row").slice(1);
    expect(rows.map((row) => row.textContent)).toEqual([
      expect.stringMatching(/^bbbbbbbb.*Oracle · L43 of 47 of 8$/),
      expect.stringMatching(/^bbbbbbbb.*Parser · L42 of 24 of 4$/),
      expect.stringMatching(/^aaaaaaaa.*Oracle · L41 of 45 of 8$/),
    ]);
  });

  it("reports a failure when loading rejects", async () => {
    const load = vi.fn<typeof loadHistory>(() => Promise.reject(new Error("broken")));
    render(
      <MemoryRouter>
        <ScoreboardPage load={load} />
      </MemoryRouter>,
    );

    expect(await screen.findByText("The scores could not be read.")).toBeInTheDocument();
  });

  it("says so when no score is published yet", async () => {
    renderWith({ status: "none" });

    expect(await screen.findByText("No scores yet")).toBeInTheDocument();
  });

  it("offers to try again after a failure", async () => {
    const load = renderWith(
      { status: "failed", reason: "GitHub answered 503." },
      { status: "ready", history },
    );

    expect(await screen.findByText("GitHub answered 503.")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));

    expect(await screen.findByRole("region", { name: "Oracle · L4" })).toBeInTheDocument();
    expect(load).toHaveBeenCalledTimes(2);
  });
});
