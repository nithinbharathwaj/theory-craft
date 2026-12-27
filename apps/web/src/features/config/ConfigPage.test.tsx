import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { MemoryRouter, Route, Routes } from "react-router";
import { afterEach, describe, expect, it, vi } from "vitest";

import type { EngineClient } from "../../engine/Engine.ts";
import { EngineError } from "../../engine/EngineError.ts";
import { mechanicMessage } from "../../engine/mechanics.ts";
import type { BuildText } from "../../engine/contract.ts";
import { BuildStoreProvider, type LoadedBuild, createBuildStore } from "../../stores/build.tsx";
import { CALC_RESULT, CONFIG_SECTIONS, fakeEngine } from "../../test/fakeEngine.ts";
import { toastStore } from "../../ui/toast/toastStore.ts";
import { ConfigPage } from "./ConfigPage.tsx";
import { readConfig } from "./configXml.ts";
import { NUMBER_DEBOUNCE_MS } from "./OptionRow.tsx";

const XML =
  '<PathOfBuilding2><Build level="1"/><Config activeConfigSet="1"><ConfigSet id="1">' +
  '<Input name="resistancePenalty" number="0"/>' +
  "</ConfigSet></Config></PathOfBuilding2>";

function buildOf(text: string): LoadedBuild {
  return {
    id: "b1",
    origin: "import",
    input: { format: "xml", text },
    result: CALC_RESULT,
    createdAt: 0,
  };
}

function renderConfig(overrides: Partial<EngineClient> = {}, text = XML) {
  const calculated: BuildText[] = [];
  const engine = fakeEngine({
    calculate: (input) => {
      calculated.push(input);
      return Promise.resolve(CALC_RESULT);
    },
    ...overrides,
  });
  const store = createBuildStore({ engine });
  store.setState({ build: buildOf(text) });
  render(
    <BuildStoreProvider store={store}>
      <MemoryRouter initialEntries={["/b/b1/config"]}>
        <Routes>
          <Route path="/b/:buildId/config" element={<ConfigPage />} />
        </Routes>
      </MemoryRouter>
    </BuildStoreProvider>,
  );
  const lastInputs = () => readConfig(calculated.at(-1)?.text ?? "").inputs;
  return { store, calculated, lastInputs };
}

afterEach(() => {
  vi.useRealTimers();
});

describe("ConfigPage", () => {
  it("shows the build's values in PoB's sections, with what is changed from the defaults", async () => {
    renderConfig();

    expect(screen.getByRole("heading", { level: 1, name: "Configuration" })).toHaveFocus();
    expect(document.title).toBe("Configuration · theory-craft");
    expect(await screen.findByRole("button", { name: "General" })).toHaveAttribute(
      "aria-expanded",
      "true",
    );
    expect(screen.getByRole("button", { name: "Enemy stats" })).toBeVisible();
    expect(
      screen.getByRole("combobox", { name: "Elemental Resistance penalty:" }),
    ).toHaveDisplayValue("Act 1 (0%)");
    expect(screen.getByRole("checkbox", { name: "Do you use Power Charges?" })).not.toBeChecked();
    expect(
      screen.getByRole("checkbox", { name: "Do you use Power Charges?" }),
    ).toHaveAccessibleDescription("Power charges grant critical strike chance.");
    expect(screen.getByRole("status")).toHaveTextContent("1 option changed from the defaults");
    expect(screen.getAllByText("changed from the default")).toHaveLength(1);
    expect(screen.getByRole("checkbox", { name: "Is the enemy Shocked?" })).toBeVisible();
    expect(screen.queryByText("Some options don't affect the numbers yet")).not.toBeInTheDocument();
    expect(screen.getByRole("complementary", { name: "Build stats" })).toBeInTheDocument();
  });

  it("writes a changed option into the build and recalculates it", async () => {
    const { store, lastInputs } = renderConfig();

    fireEvent.click(await screen.findByRole("checkbox", { name: "Do you use Power Charges?" }));

    expect(
      await screen.findByRole("textbox", { name: "# of Power Charges (if not maximum):" }),
    ).toBeVisible();
    expect(lastInputs().get("usePowerCharges")).toBe(true);
    expect(store.getState().build?.input.format).toBe("xml");
    expect(screen.getByRole("status")).toHaveTextContent("2 options changed from the defaults");
  });

  it("resets an option to its default from its reset button and from Ctrl Backspace", async () => {
    const { lastInputs } = renderConfig();

    fireEvent.click(
      await screen.findByRole("button", { name: "Reset to default (Endgame (-60%))" }),
    );

    expect(await screen.findByText("All options at their defaults")).toBeVisible();
    expect(lastInputs().has("resistancePenalty")).toBe(false);

    const list = screen.getByRole("combobox", { name: "Elemental Resistance penalty:" });
    fireEvent.change(list, { target: { value: "0" } });
    expect(await screen.findByText("1 option changed from the defaults")).toBeVisible();
    fireEvent.keyDown(list, { key: "Backspace", ctrlKey: true });
    expect(await screen.findByText("All options at their defaults")).toBeVisible();
  });

  it("applies a typed number after the debounce and rejects one out of range", async () => {
    vi.useFakeTimers();
    const { calculated, lastInputs } = renderConfig();
    await act(() => vi.runAllTimersAsync());
    const level = screen.getByRole("textbox", { name: "Enemy Level:" });

    fireEvent.change(level, { target: { value: "-5" } });
    await act(() => vi.advanceTimersByTimeAsync(NUMBER_DEBOUNCE_MS));
    expect(level).toHaveAttribute("aria-invalid", "true");
    expect(level).toHaveAccessibleDescription("Enter a whole number from 0 to 9999999.");
    expect(calculated).toEqual([]);

    fireEvent.change(level, { target: { value: "8" } });
    fireEvent.change(level, { target: { value: "83" } });
    await act(() => vi.advanceTimersByTimeAsync(NUMBER_DEBOUNCE_MS - 1));
    expect(calculated).toEqual([]);
    await act(() => vi.advanceTimersByTimeAsync(1));

    expect(calculated).toHaveLength(1);
    expect(lastInputs().get("enemyLevel")).toBe(83);
    expect(level).toHaveValue("83");
    expect(level).not.toHaveAttribute("aria-invalid");
  });

  it("resets every changed option after confirming", async () => {
    const { lastInputs } = renderConfig();

    fireEvent.click(await screen.findByRole("button", { name: "Reset all…" }));
    const dialog = screen.getByRole("dialog", { name: "Reset all 1 options to their defaults?" });
    fireEvent.click(within(dialog).getByRole("button", { name: "Reset all" }));

    expect(await screen.findByText("All options at their defaults")).toBeVisible();
    expect(lastInputs().size).toBe(0);
    expect(screen.queryByRole("button", { name: "Reset all…" })).not.toBeInTheDocument();
  });

  it("says when no option matches the search, and clears it", async () => {
    renderConfig();
    const search = await screen.findByRole("searchbox", { name: "Find an option" });

    fireEvent.change(search, { target: { value: "zzz" } });
    expect(screen.getByText("No options match “zzz”.")).toBeVisible();
    fireEvent.click(screen.getByRole("button", { name: "Clear search" }));

    expect(search).toHaveValue("");
    expect(screen.getByRole("button", { name: "General" })).toBeVisible();
  });

  it("says everything is at its default when only changed options are asked for and none are", async () => {
    renderConfig({}, buildOf("<PathOfBuilding2/>").input.text);

    fireEvent.click(await screen.findByRole("checkbox", { name: "Changed only" }));

    expect(screen.getByText("Everything is at its default.")).toBeVisible();
  });

  it("finds an option whose relevance to the build is unknown", async () => {
    renderConfig();

    fireEvent.change(await screen.findByRole("searchbox", { name: "Find an option" }), {
      target: { value: "shocked" },
    });

    expect(screen.getByRole("checkbox", { name: "Is the enemy Shocked?" })).toBeVisible();
    expect(screen.queryByRole("checkbox", { name: "Do you use Power Charges?" })).toBeNull();
  });

  it("rolls back changes the engine rejects and says so", async () => {
    vi.useFakeTimers();
    const rejected = new EngineError({ source: "build", error: { kind: "Corrupt" } });
    renderConfig({ calculate: () => Promise.reject(rejected) });
    await act(() => vi.runAllTimersAsync());
    const charges = screen.getByRole("checkbox", { name: "Do you use Power Charges?" });
    const level = screen.getByRole("textbox", { name: "Enemy Level:" });

    fireEvent.click(charges);
    fireEvent.change(level, { target: { value: "83" } });
    expect(charges).toBeChecked();
    await act(() => vi.runAllTimersAsync());

    expect(charges).not.toBeChecked();
    expect(level).toHaveValue("");
    expect(screen.getByRole("status")).toHaveTextContent("1 option changed from the defaults");
    const titles = toastStore()
      .getState()
      .items.map((item) => item.title);
    expect(titles.filter((title) => title === "Couldn't apply the change")).toHaveLength(2);
  });

  it("reports an unexpected failure instead of showing it as a rejected change", async () => {
    const report = vi.spyOn(globalThis, "reportError").mockImplementation(() => undefined);
    const bug = new TypeError("bug");
    renderConfig({ calculate: () => Promise.reject(bug) });

    fireEvent.click(await screen.findByRole("checkbox", { name: "Do you use Power Charges?" }));

    await vi.waitFor(() => {
      expect(report).toHaveBeenCalledWith(bug);
    });
  });

  it("warns when the engine reports options it does not calculate", async () => {
    const warning = mechanicMessage("config.options");
    const diagnostics = [
      { code: "unsupported-mechanic", severity: "warning", message: warning },
    ] as const;
    const { store } = renderConfig();
    act(() => {
      store.setState({
        build: { ...buildOf(XML), result: { ...CALC_RESULT, diagnostics: [...diagnostics] } },
      });
    });

    expect(await screen.findByText("Some options don't affect the numbers yet")).toBeVisible();
    expect(screen.getByText(warning)).toBeVisible();
  });

  it("collapses a section from its header", async () => {
    renderConfig();
    const header = await screen.findByRole("button", { name: "General" });

    fireEvent.click(header);

    expect(header).toHaveAttribute("aria-expanded", "false");
    expect(
      screen.queryByRole("checkbox", { name: "Do you use Power Charges?" }),
    ).not.toBeInTheDocument();
  });

  it("offers a retry when the options do not load", async () => {
    const replies = [
      () => Promise.reject(new Error("worker lost")),
      () => Promise.resolve(CONFIG_SECTIONS),
    ];
    renderConfig({ configOptions: () => replies.shift()?.() ?? Promise.resolve(CONFIG_SECTIONS) });

    fireEvent.click(await screen.findByRole("button", { name: "Try again" }));

    expect(await screen.findByRole("button", { name: "General" })).toBeVisible();
  });
});
