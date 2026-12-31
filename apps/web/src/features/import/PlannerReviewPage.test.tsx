import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { MemoryRouter, Route, Routes } from "react-router";
import { describe, expect, it } from "vitest";

import type { EngineClient } from "../../engine/Engine.ts";
import { EngineError } from "../../engine/EngineError.ts";
import type { BuildText, CalcResult, PlannerImport } from "../../engine/contract.ts";
import { type BuildLibrary, createMemoryLibrary } from "../../lib/library/savedBuild.ts";
import { BuildStoreProvider, createBuildStore } from "../../stores/build.tsx";
import { LibraryStoreProvider, createLibraryStore } from "../../stores/library.tsx";
import { CALC_RESULT, PLANNER_IMPORT, fakeEngine } from "../../test/fakeEngine.ts";
import { toastStore } from "../../ui/toast/toastStore.ts";
import { type PlannerReviewState, PlannerReviewPage } from "./PlannerReviewPage.tsx";

function renderReview(
  state: PlannerReviewState | null,
  engine: EngineClient = fakeEngine(),
  library: BuildLibrary = createMemoryLibrary(),
) {
  const store = createBuildStore({ engine, library, newId: () => "p1" });
  render(
    <BuildStoreProvider store={store}>
      <LibraryStoreProvider store={createLibraryStore({ library })}>
        <MemoryRouter initialEntries={[{ pathname: "/import/planner", state }]}>
          <Routes>
            <Route path="/import/planner" element={<PlannerReviewPage />} />
            <Route path="/import" element={<p>Import screen</p>} />
            <Route path="/b/:buildId" element={<p>Opened build</p>} />
          </Routes>
        </MemoryRouter>
      </LibraryStoreProvider>
    </BuildStoreProvider>,
  );
}

const STATE: PlannerReviewState = { fileName: "Plan [0.4].build", result: PLANNER_IMPORT };

function withResult(result: Partial<PlannerImport>): PlannerReviewState {
  return { fileName: "Plan.build", result: { ...PLANNER_IMPORT, ...result } };
}

const openButton = () => screen.getByRole("button", { name: "Open build" });

function recordingCalculate(replies: (() => Promise<CalcResult>)[] = []) {
  const builds: BuildText[] = [];
  const calculate = (build: BuildText) => {
    builds.push(build);
    return replies.shift()?.() ?? Promise.resolve(CALC_RESULT);
  };
  return { builds, calculate };
}

describe("PlannerReviewPage", () => {
  it("redirects to Import when the route has no import result", () => {
    renderReview(null);

    expect(screen.getByText("Import screen")).toBeInTheDocument();
  });

  it("shows the identity, the verdict and one row per warning, and focuses the heading", async () => {
    renderReview(STATE);

    const heading = await screen.findByRole("heading", { level: 1, name: "Check the import" });
    expect(heading).toHaveFocus();
    expect(document.title).toBe("Check the import · theory-craft");
    expect(screen.getByText("From “Plan [0.4].build”")).toBeInTheDocument();
    const identity = screen.getByRole("region", { name: "Plan" });
    expect(identity).toHaveTextContent("Witch · Infernalist");
    expect(identity).toHaveTextContent("Most of the file was matched. 2 things to check.");
    const needsLook = screen.getByRole("region", { name: "Needs a look" });
    expect(
      within(needsLook)
        .getAllByRole("button")
        .map((b) => b.textContent),
    ).toEqual([
      "Warning: 1 passive isn't in this passive treeShow 1",
      "Warning: 1 passive isn't connected to the class start, so it wasn't allocatedTheir notes are kept.Show 1",
    ]);
    expect(screen.getByRole("textbox", { name: "Build name" })).toHaveValue("Plan");
    expect(screen.getByRole("textbox", { name: "Character level" })).toHaveValue("1");
  });

  it("expands a row to its list and collapses it again", async () => {
    renderReview(STATE);
    const row = await screen.findByRole("button", { name: /connected to the class start/ });

    fireEvent.click(row);

    expect(row).toHaveAttribute("aria-expanded", "true");
    const list = screen.getByRole("list", { name: /connected to the class start/ });
    expect(list).toHaveTextContent("AttributeAttributeintelligence21Note kept");
    fireEvent.click(row);
    expect(row).toHaveAttribute("aria-expanded", "false");
    expect(row).toHaveTextContent("Show 1");
  });

  it("shows 50 ids at first and all of them on Show all", async () => {
    const ids = Array.from({ length: 51 }, (_, n) => `id${String(n)}`);
    renderReview(withResult({ warnings: { ...PLANNER_IMPORT.warnings, unknown_passives: ids } }));
    fireEvent.click(await screen.findByRole("button", { name: /in this passive tree/ }));
    const list = screen.getByRole("list", { name: /in this passive tree/ });
    expect(within(list).getAllByRole("listitem")).toHaveLength(50);

    const all = screen.getByRole("button", { name: "Show all 51" });
    fireEvent.click(all);

    expect(within(list).getAllByRole("listitem")).toHaveLength(51);
    expect(all).toHaveAccessibleName("Hide");
  });

  it("opens the build at level 1, saves it under its name and toasts", async () => {
    const library = createMemoryLibrary();
    const { builds, calculate } = recordingCalculate();
    renderReview(STATE, fakeEngine({ calculate }), library);

    fireEvent.click(await screen.findByRole("button", { name: "Open build" }));

    expect(await screen.findByText("Opened build")).toBeInTheDocument();
    expect(builds[0]?.text).toContain('level="1"');
    expect(await library.get("p1")).toMatchObject({ name: "Plan", from: "planner" });
    expect(toastStore().getState().items.at(-1)).toMatchObject({
      tone: "success",
      title: "Imported Plan",
    });
  });

  it("opens the build with Ctrl Enter using the typed name and level", async () => {
    const { builds, calculate } = recordingCalculate();
    renderReview(STATE, fakeEngine({ calculate }));
    fireEvent.change(await screen.findByRole("textbox", { name: "Build name" }), {
      target: { value: "Storm" },
    });
    fireEvent.click(screen.getByRole("button", { name: "90" }));

    fireEvent.keyDown(document.body, { key: "Enter", ctrlKey: true });

    expect(await screen.findByText("Opened build")).toBeInTheDocument();
    expect(builds[0]?.text).toContain('level="90"');
    expect(toastStore().getState().items.at(-1)).toMatchObject({ title: "Imported Storm" });
  });

  it.each([
    ["the command palette", '<div role="dialog" aria-modal="true"></div>'],
    ["a dialog", "<dialog open></dialog>"],
  ])("ignores Ctrl Enter while %s is open", async (_, layer) => {
    const { builds, calculate } = recordingCalculate();
    renderReview(STATE, fakeEngine({ calculate }));
    await screen.findByRole("button", { name: "Open build" });
    const open = document.createElement("div");
    open.innerHTML = layer;
    document.body.append(open);

    fireEvent.keyDown(document.body, { key: "Enter", ctrlKey: true });

    expect(openButton()).not.toHaveAttribute("aria-busy");
    expect(builds).toEqual([]);
    open.remove();
  });

  it("ignores a Ctrl Enter another handler already used", async () => {
    const { builds, calculate } = recordingCalculate();
    renderReview(STATE, fakeEngine({ calculate }));
    await screen.findByRole("button", { name: "Open build" });
    const used = new KeyboardEvent("keydown", { key: "Enter", ctrlKey: true, cancelable: true });
    used.preventDefault();

    act(() => {
      window.dispatchEvent(used);
    });

    expect(openButton()).not.toHaveAttribute("aria-busy");
    expect(builds).toEqual([]);
  });

  it("shows ids that name Object properties as plain ids", async () => {
    const ids = ["__proto__", "constructor", "toString", "nil"];
    renderReview(withResult({ warnings: { ...PLANNER_IMPORT.warnings, unknown_passives: ids } }));
    fireEvent.click(await screen.findByRole("button", { name: /in this passive tree/ }));

    const list = screen.getByRole("list", { name: /in this passive tree/ });
    expect(
      within(list)
        .getAllByRole("listitem")
        .map((item) => item.textContent),
    ).toEqual(["__proto__", "constructor", "toString", "An entry with no id"]);
  });

  it("refuses a level outside 1 to 100 and focuses the level field", async () => {
    const { builds, calculate } = recordingCalculate();
    renderReview(STATE, fakeEngine({ calculate }));
    const level = await screen.findByRole("textbox", { name: "Character level" });
    fireEvent.change(level, { target: { value: "101" } });

    fireEvent.click(openButton());

    expect(screen.getByText("Enter a whole number from 1 to 100.")).toBeVisible();
    expect(level).toHaveFocus();
    expect(builds).toEqual([]);
  });

  it("shows a failed calculation in a focused banner and opens the build on Try again", async () => {
    const failure = new EngineError({ source: "worker", kind: "crashed" });
    const { builds, calculate } = recordingCalculate([() => Promise.reject(failure)]);
    renderReview(STATE, fakeEngine({ calculate }));
    fireEvent.click(await screen.findByRole("button", { name: "Open build" }));

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("The calculation engine crashed and was restarted.");
    expect(alert.parentElement).toHaveFocus();
    fireEvent.click(within(alert).getByRole("button", { name: "Try again" }));

    expect(await screen.findByText("Opened build")).toBeInTheDocument();
    expect(builds).toHaveLength(2);
  });

  it("makes Choose another file the first action when nothing was recognised", async () => {
    renderReview(
      withResult({
        file_passives: 0,
        groups: [],
        warnings: { ...PLANNER_IMPORT.warnings, disconnected: [] },
      }),
    );

    const identity = await screen.findByRole("region", { name: "Plan" });
    expect(identity).toHaveTextContent("Nothing in this file was recognised.");
    expect(within(identity).getByRole("link", { name: "Choose another file" })).toHaveAttribute(
      "href",
      "/import",
    );
    expect(screen.getAllByRole("link", { name: "Choose another file" })).toHaveLength(2);
    expect(openButton()).toBeEnabled();
  });

  it("cuts a long file name in the lead and keeps the full name for screen readers", async () => {
    const fileName = `${"a".repeat(60)}.build`;
    renderReview({ fileName, result: PLANNER_IMPORT });
    await screen.findByRole("region", { name: "Plan" });

    const lead = screen.getByTitle(fileName);
    expect(lead).toHaveTextContent(`${"a".repeat(41)}….build`);
    expect(within(lead).getByText(fileName)).toHaveClass("visually-hidden");
  });
});
