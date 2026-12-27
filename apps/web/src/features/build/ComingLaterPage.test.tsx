import { fireEvent, render, screen } from "@testing-library/react";
import { MemoryRouter, Route, Routes } from "react-router";
import { describe, expect, it } from "vitest";

import { createMemoryLibrary } from "../../lib/library/savedBuild.ts";
import { BuildStoreProvider, type LoadedBuild, createBuildStore } from "../../stores/build.tsx";
import { CALC_RESULT, fakeEngine } from "../../test/fakeEngine.ts";
import { ComingLaterPage } from "./ComingLaterPage.tsx";

const BUILD: LoadedBuild = {
  id: "b1",
  origin: "import",
  input: { format: "code", text: "eJw" },
  result: CALC_RESULT,
  createdAt: 0,
};

function renderSection(path: string, open = true) {
  const store = createBuildStore({ engine: fakeEngine(), library: createMemoryLibrary() });
  if (open) store.setState({ build: BUILD });
  render(
    <BuildStoreProvider store={store}>
      <MemoryRouter initialEntries={[path]}>
        <Routes>
          <Route path="/" element={<p>Start page</p>} />
          <Route path="/b/:buildId" element={<p>Build overview</p>} />
          <Route path="/b/:buildId/:section" element={<ComingLaterPage />} />
        </Routes>
      </MemoryRouter>
    </BuildStoreProvider>,
  );
}

describe("ComingLaterPage", () => {
  it("names the section in a focused h1 and says it comes later, beside the stats", () => {
    renderSection("/b/b1/calcs");

    const heading = screen.getByRole("heading", { level: 1, name: "Calculations" });
    expect(heading).toHaveFocus();
    expect(document.title).toBe("Calculations · theory-craft");
    expect(screen.getByText("Coming in a later version")).toBeVisible();
    expect(screen.getByRole("complementary", { name: "Build stats" })).toBeInTheDocument();
  });

  it("leads back to the build overview", () => {
    renderSection("/b/b1/items");

    fireEvent.click(screen.getByRole("link", { name: "Back to the build overview" }));

    expect(screen.getByText("Build overview")).toBeVisible();
  });

  it("sends an unknown section to the build overview", () => {
    renderSection("/b/b1/wobble");

    expect(screen.getByText("Build overview")).toBeVisible();
  });

  it("sends an id this browser has not saved to Start", async () => {
    renderSection("/b/unknown/skills", false);

    expect(await screen.findByText("Start page")).toBeVisible();
  });
});
