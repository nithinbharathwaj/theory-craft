import { fireEvent, render, screen } from "@testing-library/react";
import { MemoryRouter, Route, Routes } from "react-router";
import { describe, expect, it, vi } from "vitest";

import type { EngineClient } from "../../engine/Engine.ts";
import { EngineError } from "../../engine/EngineError.ts";
import type { BuildText, CalcResult } from "../../engine/contract.ts";
import { BuildStoreProvider, createBuildStore } from "../../stores/build.tsx";
import { CALC_RESULT, ENGINE_INFO, fakeEngine } from "../../test/fakeEngine.ts";
import { ImportPage } from "./ImportPage.tsx";
import { NOT_DECODABLE } from "./importErrors.ts";

function renderImportPage(engine: EngineClient) {
  const store = createBuildStore({ engine, newId: () => "b1" });
  render(
    <BuildStoreProvider store={store}>
      <MemoryRouter>
        <Routes>
          <Route path="/" element={<ImportPage />} />
          <Route path="/b/:buildId" element={<p>Opened build</p>} />
        </Routes>
      </MemoryRouter>
    </BuildStoreProvider>,
  );
  return screen.getByRole("textbox", { name: "Build code or XML" });
}

function recordingCalculate(reply: () => Promise<CalcResult> = () => Promise.resolve(CALC_RESULT)) {
  const builds: BuildText[] = [];
  const calculate = (build: BuildText) => {
    builds.push(build);
    return reply();
  };
  return { builds, calculate };
}

const importButton = () => screen.getByRole("button", { name: "Import build" });

describe("ImportPage", () => {
  it("imports the pasted code on Ctrl+Enter and opens the build", async () => {
    const { builds, calculate } = recordingCalculate();
    const field = renderImportPage(fakeEngine({ calculate }));

    fireEvent.change(field, { target: { value: "eJw" } });
    fireEvent.keyDown(field, { key: "Enter", ctrlKey: true });

    expect(await screen.findByText("Opened build")).toBeInTheDocument();
    expect(builds).toEqual([{ format: "code", text: "eJw" }]);
  });

  it("ignores a second submit while an import is running", async () => {
    let finish: (result: CalcResult) => void = () => undefined;
    const pending = new Promise<CalcResult>((resolve) => {
      finish = resolve;
    });
    const { builds, calculate } = recordingCalculate(() => pending);
    const field = renderImportPage(fakeEngine({ calculate }));
    fireEvent.change(field, { target: { value: "eJw" } });

    fireEvent.click(importButton());
    fireEvent.keyDown(field, { key: "Enter", metaKey: true });
    fireEvent.click(importButton());
    finish(CALC_RESULT);

    expect(await screen.findByText("Opened build")).toBeInTheDocument();
    expect(builds).toHaveLength(1);
  });

  it("asks for a build when the field is empty without calling the engine", () => {
    const { builds, calculate } = recordingCalculate();
    renderImportPage(fakeEngine({ calculate }));

    fireEvent.click(importButton());

    expect(screen.getByRole("alert")).toHaveTextContent("Paste a build code or XML first.");
    expect(builds).toEqual([]);
  });

  it("shows an engine failure in an alert that takes focus", async () => {
    const corrupt = new EngineError({ source: "build", error: { kind: "Corrupt" } });
    const field = renderImportPage(fakeEngine({ calculate: () => Promise.reject(corrupt) }));
    fireEvent.change(field, { target: { value: "eJw" } });

    fireEvent.click(importButton());

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent(NOT_DECODABLE);
    expect(document.activeElement).toContainElement(alert);
  });

  it("names the tree version of the engine that rejected the build", async () => {
    const unsupported = new EngineError({
      source: "build",
      error: { kind: "UnsupportedTreeVersion" },
    });
    const field = renderImportPage(
      fakeEngine({
        load: () => Promise.resolve({ ...ENGINE_INFO, treeVersion: "0_4" }),
        calculate: () => Promise.reject(unsupported),
      }),
    );
    fireEvent.change(field, { target: { value: "eJw" } });

    fireEvent.click(importButton());

    expect(await screen.findByRole("alert")).toHaveTextContent("Only 0_4 is supported.");
  });

  it("imports a picked example as a build code", async () => {
    const samples = [{ id: "witch", label: "Witch example", code: "eJxS" }];
    vi.spyOn(globalThis, "fetch").mockResolvedValue(Response.json(samples));
    const { builds, calculate } = recordingCalculate();
    renderImportPage(fakeEngine({ calculate }));

    fireEvent.click(screen.getByRole("button", { name: "Try an example" }));
    fireEvent.click(await screen.findByRole("button", { name: "Witch example" }));

    expect(await screen.findByText("Opened build")).toBeInTheDocument();
    expect(builds).toEqual([{ format: "code", text: "eJxS" }]);
  });
});
