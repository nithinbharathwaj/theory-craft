import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { MemoryRouter, Route, Routes, useLocation } from "react-router";
import { describe, expect, it, vi } from "vitest";

import type { EngineClient } from "../../engine/Engine.ts";
import { EngineError } from "../../engine/EngineError.ts";
import type { BuildText, CalcResult, PlannerImport } from "../../engine/contract.ts";
import { createMemoryLibrary } from "../../lib/library/savedBuild.ts";
import { BuildStoreProvider, createBuildStore } from "../../stores/build.tsx";
import { LibraryStoreProvider, createLibraryStore } from "../../stores/library.tsx";
import { CALC_RESULT, ENGINE_INFO, PLANNER_IMPORT, fakeEngine } from "../../test/fakeEngine.ts";
import { ImportPage } from "./ImportPage.tsx";
import { MAX_PLANNER_BYTES, MAX_XML_BYTES } from "../../engine/contract.ts";
import {
  NOT_DECODABLE,
  PLANNER_EMPTY,
  PLANNER_UNREADABLE,
  WRONG_FILE_TYPE,
} from "./importErrors.ts";
import { PlannerReviewStateSchema } from "./PlannerReviewPage.tsx";

function ReviewProbe() {
  const state = PlannerReviewStateSchema.parse(useLocation().state);
  return <p>Review of {state.fileName ?? "pasted text"}</p>;
}

function renderImportPage(
  engine: EngineClient,
  startEngine = false,
  library = createLibraryStore({ library: createMemoryLibrary() }),
  state: unknown = null,
) {
  const store = createBuildStore({ engine, newId: () => "b1" });
  if (startEngine) void store.getState().startEngine();
  render(
    <BuildStoreProvider store={store}>
      <LibraryStoreProvider store={library}>
        <MemoryRouter initialEntries={[{ pathname: "/", state }]}>
          <Routes>
            <Route path="/" element={<ImportPage />} />
            <Route path="/import/planner" element={<ReviewProbe />} />
            <Route path="/b/:buildId" element={<p>Opened build</p>} />
          </Routes>
        </MemoryRouter>
      </LibraryStoreProvider>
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
  it("warns that builds last only for the tab when the library is session-only", async () => {
    const library = createLibraryStore({ library: createMemoryLibrary() });
    await library.getState().refresh();

    renderImportPage(fakeEngine(), false, library);

    expect(screen.getByText("This browser isn't letting us save builds")).toBeVisible();
  });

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

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "it currently supports passive tree 0_4.",
    );
  });

  it("imports a picked example as a build code", async () => {
    const samples = [
      { id: "witch", label: "Witch example", code: "eJxS", className: "Witch", level: 50 },
    ];
    vi.spyOn(globalThis, "fetch").mockResolvedValue(Response.json(samples));
    const { builds, calculate } = recordingCalculate();
    renderImportPage(fakeEngine({ calculate }));

    fireEvent.click(screen.getByRole("button", { name: "Try an example" }));
    fireEvent.click(await screen.findByRole("menuitem", { name: "Witch example" }));

    expect(await screen.findByText("Opened build")).toBeInTheDocument();
    expect(builds).toEqual([{ format: "code", text: "eJxS" }]);
  });

  it("focuses the first example once the examples load", async () => {
    const samples = [
      { id: "witch", label: "Witch example", code: "eJxS", className: "Witch", level: 50 },
    ];
    vi.spyOn(globalThis, "fetch").mockResolvedValue(Response.json(samples));
    renderImportPage(fakeEngine());

    fireEvent.click(screen.getByRole("button", { name: "Try an example" }));

    expect(await screen.findByRole("menuitem", { name: "Witch example" })).toHaveFocus();
  });

  it.each([
    ["has loaded", true, ["Decoding", "Reading build", "Calculating"]],
    ["is still loading", false, ["Loading engine"]],
  ])("lists the import steps, none done, while the engine %s", async (_, started, expected) => {
    const hold = () => new Promise<never>(() => undefined);
    const field = renderImportPage(fakeEngine({ calculate: hold }), started);
    await act(() => Promise.resolve());
    fireEvent.change(field, { target: { value: "eJw" } });

    fireEvent.click(importButton());

    const steps = await screen.findByRole("list", { name: "Import progress" });
    const labels = within(steps)
      .getAllByRole("listitem")
      .map((step) => step.textContent);
    expect(labels).toEqual(expected);
    expect(steps).toHaveAttribute("aria-busy", "true");
  });

  it("removes the import steps when the import fails", async () => {
    const corrupt = new EngineError({ source: "build", error: { kind: "Corrupt" } });
    const field = renderImportPage(fakeEngine({ calculate: () => Promise.reject(corrupt) }), true);
    fireEvent.change(field, { target: { value: "eJw" } });

    fireEvent.click(importButton());

    await screen.findByRole("alert");
    expect(screen.queryByRole("list", { name: "Import progress" })).toBeNull();
  });

  it("refuses a dropped file over the XML limit without reading it", async () => {
    const field = renderImportPage(fakeEngine());
    const huge = new File(["<x/>"], "huge.xml");
    Object.defineProperty(huge, "size", { value: MAX_XML_BYTES + 1 });
    const read = vi.spyOn(huge, "text");

    fireEvent.drop(field, { dataTransfer: { types: ["Files"], files: [huge] } });

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "This build is too large to import (over 16 MB).",
    );
    expect(read).not.toHaveBeenCalled();
    expect(field).toHaveValue("");
  });

  it("refuses an opened file over the XML limit", async () => {
    renderImportPage(fakeEngine());
    const picker = document.querySelector<HTMLInputElement>("input[type=file]");
    const huge = new File(["<x/>"], "huge.xml");
    Object.defineProperty(huge, "size", { value: MAX_XML_BYTES + 1 });
    if (picker === null) throw new Error("no file input");

    fireEvent.change(picker, { target: { files: [huge] } });

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "This build is too large to import (over 16 MB).",
    );
  });

  it("ignores a file dropped while an import is running", async () => {
    const hold = () => new Promise<never>(() => undefined);
    const field = renderImportPage(fakeEngine({ calculate: hold }));
    fireEvent.change(field, { target: { value: "eJw" } });
    fireEvent.click(importButton());

    fireEvent.drop(field, {
      dataTransfer: { types: ["Files"], files: [new File(["<x/>"], "other.xml")] },
    });
    await act(() => Promise.resolve());

    expect(field).toHaveValue("eJw");
  });

  it("keeps the drop hint while the file moves over the area's children", () => {
    const field = renderImportPage(fakeEngine());
    const area = field.parentElement;
    if (area === null) throw new Error("no code area");
    const files = { types: ["Files"], files: [] };

    fireEvent.dragEnter(area, { dataTransfer: files });
    fireEvent.dragEnter(field, { dataTransfer: files });
    fireEvent.dragLeave(area, { dataTransfer: files });
    expect(screen.getByText("Drop to import")).toBeInTheDocument();
    fireEvent.dragLeave(field, { dataTransfer: files });
    expect(screen.queryByText("Drop to import")).toBeNull();

    fireEvent.dragEnter(field, { dataTransfer: files });
    fireEvent.drop(field, { dataTransfer: files });
    expect(screen.queryByText("Drop to import")).toBeNull();
  });

  it.each([
    ["an XML file", "build.xml", "<PathOfBuilding2/>"],
    ["a text file", "code.txt", "eJw"],
  ])("fills the code area with %s dropped on it", async (_, name, text) => {
    const field = renderImportPage(fakeEngine());

    fireEvent.drop(field, { dataTransfer: { types: ["Files"], files: [new File([text], name)] } });

    await waitFor(() => {
      expect(field).toHaveValue(text);
    });
  });

  it("refuses a dropped file of another type", async () => {
    const field = renderImportPage(fakeEngine());

    fireEvent.drop(field, {
      dataTransfer: { types: ["Files"], files: [new File(["x"], "build.png")] },
    });

    expect(await screen.findByRole("alert")).toHaveTextContent(WRONG_FILE_TYPE);
    expect(field).toHaveValue("");
  });
});

describe("ImportPage planner files", () => {
  function recordingPlanner(
    reply: () => Promise<PlannerImport> = () => Promise.resolve(PLANNER_IMPORT),
  ) {
    const read: Uint8Array[] = [];
    const importPlanner = (bytes: Uint8Array) => {
      read.push(bytes);
      return reply();
    };
    return { read, importPlanner };
  }

  const bytes = (text: string) => Array.from(new TextEncoder().encode(text));
  const sent = (read: readonly Uint8Array[]) => read.map((chunk) => Array.from(chunk));

  function pick(file: File) {
    const picker = document.querySelector<HTMLInputElement>("input[type=file]");
    if (picker === null) throw new Error("no file input");
    fireEvent.change(picker, { target: { files: [file] } });
  }

  it("imports an opened .build file as bytes and opens the review", async () => {
    const { read, importPlanner } = recordingPlanner();
    const field = renderImportPage(fakeEngine({ importPlanner }));

    pick(new File(["\uFEFF{}"], "Plan.BUILD"));

    expect(await screen.findByText("Review of Plan.BUILD")).toBeInTheDocument();
    expect(sent(read)).toEqual([bytes("\uFEFF{}")]);
    expect(field).not.toBeInTheDocument();
  });

  it("shows the planner steps while the file is matched", async () => {
    renderImportPage(
      fakeEngine({ importPlanner: () => new Promise<never>(() => undefined) }),
      true,
    );

    pick(new File(["{}"], "plan.json"));

    const steps = await screen.findByRole("list", { name: "Import progress" });
    expect(steps).toHaveAttribute("aria-busy", "true");
    expect(
      within(steps)
        .getAllByRole("listitem")
        .map((step) => step.textContent),
    ).toEqual(["Reading file", "Matching passives and gems"]);
  });

  it("sends a dropped .txt file that sniffs as planner JSON to the planner import", async () => {
    const { read, importPlanner } = recordingPlanner();
    const field = renderImportPage(fakeEngine({ importPlanner }));
    const panel = field.closest("div[class*=panel]");
    if (panel === null) throw new Error("no panel");

    fireEvent.drop(panel, {
      dataTransfer: { types: ["Files"], files: [new File(["// plan\n[]"], "plan.txt")] },
    });

    expect(await screen.findByText("Review of plan.txt")).toBeInTheDocument();
    expect(sent(read)).toEqual([bytes("// plan\n[]")]);
  });

  it.each([
    ["an empty .build file", new File([], "plan.build"), PLANNER_EMPTY],
    ["a file of another type", new File(["{}"], "plan.png"), WRONG_FILE_TYPE],
  ])("refuses %s without importing it", async (_, file, message) => {
    const { read, importPlanner } = recordingPlanner();
    renderImportPage(fakeEngine({ importPlanner }));

    pick(file);

    expect(await screen.findByRole("alert")).toHaveTextContent(message);
    expect(read).toEqual([]);
  });

  it("refuses a planner file over the limit without reading it", async () => {
    renderImportPage(fakeEngine());
    const huge = new File(["{}"], "huge.build");
    Object.defineProperty(huge, "size", { value: MAX_PLANNER_BYTES + 1 });
    const readBytes = vi.spyOn(huge, "arrayBuffer");

    pick(huge);

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "This file is too large to import (over 16 MB).",
    );
    expect(readBytes).not.toHaveBeenCalled();
  });

  it("says a file that can't be read should be chosen again", async () => {
    renderImportPage(fakeEngine());
    const gone = new File(["{}"], "gone.build");
    vi.spyOn(gone, "arrayBuffer").mockRejectedValue(new DOMException("gone", "NotFoundError"));

    pick(gone);

    expect(await screen.findByRole("alert")).toHaveTextContent(PLANNER_UNREADABLE);
  });

  it("shows the engine's planner fault in the focused error banner", async () => {
    const fault = new EngineError({
      source: "build",
      error: { kind: "InvalidPlanner", fault: { kind: "NotJson" } },
    });
    const field = renderImportPage(fakeEngine({ importPlanner: () => Promise.reject(fault) }));

    pick(new File(["{"], "plan.build"));

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("This file isn't valid JSON");
    expect(alert.parentElement).toHaveFocus();
    expect(field).toHaveValue("");
  });

  it("detects pasted planner JSON and imports its UTF-8 bytes", async () => {
    const { read, importPlanner } = recordingPlanner();
    const field = renderImportPage(fakeEngine({ importPlanner }));

    fireEvent.change(field, { target: { value: ' {"name": "Ünï"}' } });
    expect(screen.getByText("Planner file (.build) detected")).toBeInTheDocument();
    fireEvent.click(importButton());

    expect(await screen.findByText("Review of pasted text")).toBeInTheDocument();
    expect(sent(read)).toEqual([bytes(' {"name": "Ünï"}')]);
  });

  it("imports a file handed over in the route state at once", async () => {
    const { read, importPlanner } = recordingPlanner();
    const file = new File(["{}"], "handed.build");
    renderImportPage(fakeEngine({ importPlanner }), false, undefined, { file });

    expect(await screen.findByText("Review of handed.build")).toBeInTheDocument();
    expect(read).toHaveLength(1);
  });

  it("opens the file picker on Ctrl O", () => {
    renderImportPage(fakeEngine());
    const picker = document.querySelector<HTMLInputElement>("input[type=file]");
    if (picker === null) throw new Error("no file input");
    const opened = vi.spyOn(picker, "click").mockImplementation(() => undefined);

    fireEvent.keyDown(window, { key: "o", ctrlKey: true });

    expect(opened).toHaveBeenCalledOnce();
  });

  it("leaves Ctrl O alone while the command palette is open", () => {
    renderImportPage(fakeEngine());
    const picker = document.querySelector<HTMLInputElement>("input[type=file]");
    if (picker === null) throw new Error("no file input");
    const opened = vi.spyOn(picker, "click").mockImplementation(() => undefined);
    const palette = document.createElement("div");
    palette.setAttribute("role", "dialog");
    palette.setAttribute("aria-modal", "true");
    document.body.append(palette);

    fireEvent.keyDown(window, { key: "o", ctrlKey: true });

    expect(opened).not.toHaveBeenCalled();
    palette.remove();
  });
});
