import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { MemoryRouter, Route, Routes, useLocation } from "react-router";
import { describe, expect, it } from "vitest";
import type { StoreApi } from "zustand";

import type { EngineClient } from "../../engine/Engine.ts";
import { EngineError } from "../../engine/EngineError.ts";
import type { BuildText, ClassInfo } from "../../engine/contract.ts";
import { type BuildState, BuildStoreProvider, createBuildStore } from "../../stores/build.tsx";
import { WITCH, fakeEngine } from "../../test/fakeEngine.ts";
import { toastStore } from "../../ui/toast/toastStore.ts";
import { NewBuildFlow } from "./NewBuildFlow.tsx";

const MONK: ClassInfo = { ...WITCH, id: 4, name: "Monk", ascendancies: [] };

function Where() {
  const location = useLocation();
  return <output aria-label="location">{location.pathname + location.search}</output>;
}

function renderFlow(
  url: string,
  engine: EngineClient = fakeEngine(),
  store: StoreApi<BuildState> = createBuildStore({ engine, newId: () => "b1" }),
) {
  render(
    <BuildStoreProvider store={store}>
      <MemoryRouter initialEntries={[url]}>
        <Routes>
          <Route path="/new/:step" element={<NewBuildFlow />} />
          <Route path="/b/:buildId" element={<p>Opened build</p>} />
        </Routes>
        <Where />
      </MemoryRouter>
    </BuildStoreProvider>,
  );
}

const where = () => screen.getByRole("status", { name: "location" });
const press = (name: string) => {
  fireEvent.click(screen.getByRole("button", { name }));
};

describe("NewBuildFlow", () => {
  it("asks for a class when Next is pressed with none chosen", async () => {
    renderFlow("/new/class");
    await screen.findByRole("radio", { name: /^Witch\./ });

    press("Next: Ascendancy");

    expect(screen.getByText("Choose a class to continue.")).toBeInTheDocument();
    expect(screen.getByRole("group", { name: "Choose a class" })).toHaveAttribute(
      "aria-invalid",
      "true",
    );
    expect(screen.getByRole("radio", { name: /^Witch\./ })).toHaveFocus();
    expect(where()).toHaveTextContent("/new/class");
  });

  it("names a class card by its attributes and moves to the ascendancy step", async () => {
    renderFlow("/new/class");
    const witch = await screen.findByRole("radio", {
      name: "Witch. Intelligence. Strength 7, Dexterity 7, Intelligence 15.",
    });

    fireEvent.click(witch);
    press("Next: Ascendancy");

    expect(await screen.findByRole("heading", { name: "Choose an ascendancy" })).toHaveFocus();
    expect(where()).toHaveTextContent("/new/ascendancy?class=witch");
  });

  it("advances on a double-click", async () => {
    renderFlow("/new/ascendancy?class=witch");
    const later = await screen.findByRole("radio", { name: /^Decide later/ });
    const card = later.closest("label");
    if (card === null) throw new Error("no card");

    fireEvent.doubleClick(card);

    expect(await screen.findByRole("heading", { name: "Name and level" })).toBeInTheDocument();
    expect(where()).toHaveTextContent("/new/details?class=witch&ascendancy=later&level=1");
  });

  it("pre-selects Decide later for a class without ascendancies", async () => {
    renderFlow(
      "/new/ascendancy?class=monk",
      fakeEngine({ classes: () => Promise.resolve([MONK]) }),
    );

    expect(await screen.findByRole("radio", { name: /^Decide later/ })).toBeChecked();
    expect(screen.getByText("The Monk has no ascendancies in this version.")).toBeInTheDocument();
  });

  it("sends an unknown class back to the class step with a notice", async () => {
    renderFlow("/new/details?class=templar&ascendancy=later");

    expect(
      await screen.findByText(
        "That class isn't in this version's game data. Choose a class to continue.",
      ),
    ).toBeInTheDocument();
    expect(where()).toHaveTextContent(/^\/new\/class$/);
  });

  it.each([
    ["an unknown class on the class step", "/new/class?class=templar", "class", "/new/class"],
    [
      "an unknown ascendancy on the ascendancy step",
      "/new/ascendancy?class=witch&ascendancy=templar",
      "ascendancy",
      "/new/ascendancy?class=witch",
    ],
  ])("replaces %s with its step and a notice", async (_name, url, what, target) => {
    renderFlow(url);

    expect(
      await screen.findByText(
        `That ${what} isn't in this version's game data. Choose ${what === "class" ? "a class" : "an ascendancy"} to continue.`,
      ),
    ).toBeInTheDocument();
    expect(where().textContent).toBe(target);
  });

  it("keeps the ascendancy when going back from a linked details page", async () => {
    renderFlow("/new/details?class=witch&ascendancy=infernalist");
    await screen.findByRole("textbox", { name: "Build name" });

    press("Back");

    expect(await screen.findByRole("radio", { name: /^Infernalist\./ })).toBeChecked();
    expect(where()).toHaveTextContent("/new/ascendancy?class=witch&ascendancy=infernalist");
  });

  it("creates the build with the default name and opens it", async () => {
    const builds: BuildText[] = [];
    renderFlow(
      "/new/details?class=witch&ascendancy=infernalist&level=50",
      fakeEngine({
        calculate: (build) => {
          builds.push(build);
          return Promise.resolve({
            output: {},
            diagnostics: [],
            skillFlags: [],
            allocatedNodes: [],
            timings: { totalMs: 1 },
          });
        },
      }),
    );
    expect(await screen.findByRole("textbox", { name: "Build name" })).toHaveValue(
      "Infernalist build",
    );

    press("Create build");

    expect(await screen.findByText("Opened build")).toBeInTheDocument();
    expect(builds[0]?.text).toContain('level="50" className="Witch" ascendClassName="Infernalist"');
  });

  it("refuses a level outside 1 to 100 without calling the engine", async () => {
    const builds: BuildText[] = [];
    renderFlow(
      "/new/details?class=witch&ascendancy=later",
      fakeEngine({
        calculate: (build) => {
          builds.push(build);
          return Promise.reject(new Error("not called"));
        },
      }),
    );
    const level = await screen.findByRole("textbox", { name: "Character level" });

    fireEvent.change(level, { target: { value: "0" } });
    press("Create build");

    expect(screen.getByText("Enter a whole number from 1 to 100.")).toBeInTheDocument();
    expect(level).toHaveFocus();
    expect(builds).toEqual([]);
  });

  it("calculates once when Create is pressed twice", async () => {
    let calls = 0;
    renderFlow(
      "/new/details?class=witch&ascendancy=later&level=1",
      fakeEngine({
        calculate: () => {
          calls += 1;
          return new Promise<never>(() => undefined);
        },
      }),
    );
    await screen.findByRole("textbox", { name: "Build name" });

    press("Create build");
    press("Create build");

    await waitFor(() => {
      expect(calls).toBeGreaterThan(0);
    });
    expect(calls).toBe(1);
  });

  it("drops a failed-create alert after leaving the step", async () => {
    renderFlow(
      "/new/details?class=witch&ascendancy=later&level=37",
      fakeEngine({
        calculate: () =>
          Promise.reject(
            new EngineError({ source: "build", error: { kind: "Unsupported", feature: "x" } }),
          ),
      }),
    );
    await screen.findByRole("textbox", { name: "Build name" });
    press("Create build");
    await screen.findByRole("alert");

    press("Back");
    await screen.findByRole("heading", { name: "Choose an ascendancy" });
    press("Next: Details");

    expect(await screen.findByRole("textbox", { name: "Build name" })).toBeInTheDocument();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("shows a failed create in a focused alert and keeps the values", async () => {
    const failure = new EngineError({
      source: "build",
      error: { kind: "Unsupported", feature: "x" },
    });
    renderFlow(
      "/new/details?class=witch&ascendancy=later&level=37",
      fakeEngine({ calculate: () => Promise.reject(failure) }),
    );
    await screen.findByRole("textbox", { name: "Character level" });

    press("Create build");

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("theory-craft can't read this build yet: it uses x.");
    expect(alert.parentElement).toHaveFocus();
    expect(screen.getByRole("textbox", { name: "Character level" })).toHaveValue("37");
  });
});

describe("NewBuildFlow editing", () => {
  async function openBuild(): Promise<StoreApi<BuildState>> {
    let ids = 0;
    const store = createBuildStore({ engine: fakeEngine(), newId: () => `b${String(++ids)}` });
    await store
      .getState()
      .createBuild({ classId: 1, ascendancy: null, level: 1, name: "Fire witch" });
    return store;
  }

  it("saves the changed level to the same build under its name", async () => {
    const store = await openBuild();
    renderFlow("/new/details?class=witch&ascendancy=later&level=1&edit=b1", fakeEngine(), store);
    expect(await screen.findByRole("textbox", { name: "Build name" })).toHaveValue("Fire witch");
    fireEvent.change(screen.getByRole("textbox", { name: "Character level" }), {
      target: { value: "50" },
    });

    press("Save changes");

    expect(await screen.findByText("Opened build")).toBeInTheDocument();
    expect(where()).toHaveTextContent(/^\/b\/b1$/);
    expect(store.getState().build).toMatchObject({
      id: "b1",
      name: "Fire witch",
      character: { level: 50 },
    });
    expect(toastStore().getState().items.at(-1)).toMatchObject({ title: "Updated Fire witch" });
  });

  it("keeps editing when going back to an earlier step", async () => {
    const store = await openBuild();
    renderFlow("/new/details?class=witch&ascendancy=later&level=1&edit=b1", fakeEngine(), store);
    await screen.findByRole("textbox", { name: "Build name" });

    press("Back");

    await screen.findByRole("radio", { name: /^Decide later/ });
    expect(where()).toHaveTextContent("/new/ascendancy?class=witch&ascendancy=later&edit=b1");
  });

  it("drops an edit id that is not the open build and says so", async () => {
    renderFlow("/new/details?class=witch&ascendancy=later&level=1&edit=gone");

    expect(
      await screen.findByText(
        "That build isn't open in this browser, so this creates a new build.",
      ),
    ).toBeInTheDocument();
    expect(where().textContent).toBe("/new/details?class=witch&ascendancy=later&level=1");
    expect(screen.getByRole("button", { name: "Create build" })).toBeInTheDocument();
  });

  it("keeps editing when an unknown ascendancy sends it back a step", async () => {
    const store = await openBuild();
    renderFlow("/new/details?class=witch&ascendancy=templar&level=1&edit=b1", fakeEngine(), store);

    await screen.findByRole("radio", { name: /^Decide later/ });
    expect(where().textContent).toBe("/new/ascendancy?class=witch&edit=b1");
  });
});
