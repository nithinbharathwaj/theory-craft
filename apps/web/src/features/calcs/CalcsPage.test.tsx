import { fireEvent, render, screen, within } from "@testing-library/react";
import { MemoryRouter, Route, Routes } from "react-router";
import { describe, expect, it } from "vitest";

import type { EngineClient } from "../../engine/Engine.ts";
import { EngineError } from "../../engine/EngineError.ts";
import type { Breakdown, CalcResult, Contribution } from "../../engine/contract.ts";
import { BuildStoreProvider, createBuildStore } from "../../stores/build.tsx";
import { fakeEngine } from "../../test/fakeEngine.ts";
import { CalcsPage } from "./CalcsPage.tsx";

const RESULT: CalcResult = {
  output: { Life: 285, Mana: 67, FireResist: 90, MissingFireResist: 0, FireResistOverCap: 50 },
  diagnostics: [],
  skillFlags: [],
  allocatedNodes: [],
  timings: { totalMs: 2 },
};

function row(
  kind: Contribution["kind"],
  value: number,
  source: string,
  rest: Partial<Contribution> = {},
): Contribution {
  return { term: "Value", kind, value, source, sourceName: null, tags: [], ...rest };
}

const LIFE: Breakdown = [
  row("Base", 28, "Base", { tags: ["Multiplier"] }),
  row("Base", 200, "Item:Ring 1:Ruby Ring"),
  row("Inc", 25, "Tree:1234", { sourceName: "Constitution" }),
];

async function renderCalcs(path: string, explain: EngineClient["explain"]) {
  const store = createBuildStore({
    engine: fakeEngine({ calculate: () => Promise.resolve(RESULT), explain }),
    newId: () => "b1",
  });
  await store.getState().importBuild({ format: "code", text: "eJw" });
  render(
    <BuildStoreProvider store={store}>
      <MemoryRouter initialEntries={[path]}>
        <Routes>
          <Route path="/b/:buildId/calcs" element={<CalcsPage />} />
          <Route path="/" element={<p>Start</p>} />
        </Routes>
      </MemoryRouter>
    </BuildStoreProvider>,
  );
}

function panel() {
  return screen.getByRole("region", { name: /^Total Life|^Fire Resistance|^Armour/ });
}

describe("CalcsPage", () => {
  it("shows the stat's value, formula and a table per section with its total", async () => {
    await renderCalcs("/b/b1/calcs?stat=Life", () => Promise.resolve(LIFE));

    expect(await screen.findByRole("table", { name: "Base, total +28" })).toBeInTheDocument();
    const flat = screen.getByRole("table", { name: "Flat, total +200" });
    expect(within(flat).getByRole("row", { name: /Ring 1:Ruby Ring · Item/ })).toBeInTheDocument();
    expect(screen.getByRole("row", { name: /Constitution · Tree/ })).toBeInTheDocument();
    expect(
      screen.getByRole("table", { name: "Increased and reduced, total +25%" }),
    ).toBeInTheDocument();
    expect(within(panel()).getByText("285", { selector: "header span" })).toBeInTheDocument();
    expect(screen.getByLabelText("Formula")).toHaveTextContent(
      "(28base+200flat)×1 + 25%inc=285value",
    );
  });

  it("asks the engine for the stat in the query and shows the maximum that caps it", async () => {
    const asked: string[] = [];
    await renderCalcs("/b/b1/calcs?stat=FireResist", (_, stat) => {
      asked.push(stat);
      return Promise.resolve([
        row("Base", -60, "Base"),
        row("Base", 200, "Custom:A"),
        row("Base", 75, "Base", { term: "Maximum" }),
        row("Base", 20, "Custom:A", { term: "Maximum" }),
      ]);
    });

    expect(await screen.findByRole("table", { name: "Base, total −60" })).toBeInTheDocument();
    expect(asked).toEqual(["FireResist"]);
    expect(screen.getByRole("table", { name: "Maximum, total 90" })).toBeInTheDocument();
    expect(screen.getByLabelText("Formula")).toHaveTextContent(
      "(−60base+200flat)capped at90max=90value",
    );
    expect(screen.getByRole("link", { name: /^Fire Resistance/ })).toHaveAttribute(
      "aria-current",
      "page",
    );
  });

  it("defaults an unknown stat to Total Life", async () => {
    await renderCalcs("/b/b1/calcs?stat=Nope", () => Promise.resolve(LIFE));

    expect(
      await screen.findByRole("heading", { level: 2, name: "Total Life" }),
    ).toBeInTheDocument();
  });

  it("filters the rows to the selected source chips", async () => {
    await renderCalcs("/b/b1/calcs?stat=Life", () => Promise.resolve(LIFE));

    fireEvent.click(await screen.findByRole("button", { name: "Items 1" }));

    expect(screen.getByRole("button", { name: "Items 1" })).toHaveAttribute("aria-pressed", "true");
    expect(
      screen.getAllByRole("table").map((table) => table.querySelector("caption")?.textContent),
    ).toEqual(["Flat, total +200"]);
  });

  it("shows the top 12 rows of a long section until Show all is pressed", async () => {
    const many = Array.from({ length: 13 }, (_, i) => row("Inc", i + 1, `Tree:${String(i)}`));
    await renderCalcs("/b/b1/calcs?stat=Life", () => Promise.resolve(many));

    const table = await screen.findByRole("table");
    expect(within(table).getAllByRole("row")).toHaveLength(13);
    fireEvent.click(screen.getByRole("button", { name: "Show all 13" }));
    expect(within(table).getAllByRole("row")).toHaveLength(14);
  });

  it.each<[string, Breakdown, string]>([
    ["no breakdown", null, "A breakdown for this stat isn’t available yet."],
    ["no sources", [], "Nothing modifies this stat; it’s the base value."],
  ])("says so for a stat with %s", async (_, breakdown, text) => {
    await renderCalcs("/b/b1/calcs?stat=Life", () => Promise.resolve(breakdown));

    expect(await screen.findByText(text)).toBeInTheDocument();
  });

  it("says a stat the engine did not calculate isn't calculated yet", async () => {
    await renderCalcs("/b/b1/calcs?stat=Armour", () => Promise.resolve(null));

    expect(await screen.findByText("This stat isn’t calculated yet.")).toBeInTheDocument();
  });

  it("shows a failed breakdown as an error that Retry asks again for", async () => {
    let calls = 0;
    await renderCalcs("/b/b1/calcs?stat=Life", () => {
      calls += 1;
      return calls === 1
        ? Promise.reject(new EngineError({ source: "worker", kind: "timeout" }))
        : Promise.resolve(LIFE);
    });

    expect(await screen.findByText(/^Couldn't break this stat down/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Retry" }));

    expect(await screen.findByRole("table", { name: "Base, total +28" })).toBeInTheDocument();
    expect(calls).toBe(2);
  });

  it("narrows the stat index, of the stats the sidebar shows, to the search", async () => {
    await renderCalcs("/b/b1/calcs?stat=Life", () => Promise.resolve(LIFE));

    fireEvent.change(screen.getByRole("searchbox", { name: "Find a stat" }), {
      target: { value: "mana" },
    });

    const index = screen.getByRole("navigation", { name: "Stats" });
    expect(
      within(index)
        .getAllByRole("link")
        .map((link) => link.textContent),
    ).toEqual(["Total Mana67"]);
  });

  it("returns to the start page for a build that is not open", async () => {
    await renderCalcs("/b/other/calcs", () => Promise.resolve(LIFE));

    expect(screen.getByText("Start")).toBeInTheDocument();
  });
});
