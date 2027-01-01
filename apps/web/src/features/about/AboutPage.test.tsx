import { fireEvent, render, screen } from "@testing-library/react";
import { MemoryRouter } from "react-router";
import { createStore } from "zustand";
import { describe, expect, it } from "vitest";

import { DISCLAIMER } from "../../lib/project.ts";
import { BuildStoreProvider, createBuildStore } from "../../stores/build.tsx";
import { type PreferencesState, SYSTEM_PREFERENCES } from "../../stores/preferences.ts";
import { PreferencesStoreProvider } from "../../stores/preferencesContext.tsx";
import { fakeEngine } from "../../test/fakeEngine.ts";
import { AboutPage } from "./AboutPage.tsx";

function renderAbout() {
  const preferences = createStore<PreferencesState>()((set) => ({
    ...SYSTEM_PREFERENCES,
    setPreference: (key, value) => {
      set({ [key]: value });
    },
  }));
  render(
    <BuildStoreProvider store={createBuildStore({ engine: fakeEngine() })}>
      <PreferencesStoreProvider store={preferences}>
        <MemoryRouter>
          <AboutPage />
        </MemoryRouter>
      </PreferencesStoreProvider>
    </BuildStoreProvider>,
  );
  return preferences;
}

describe("AboutPage", () => {
  it("states the disclaimer and credits Path of Building Community and Grinding Gear Games", () => {
    renderAbout();

    expect(screen.getByText(DISCLAIMER)).toBeInTheDocument();
    expect(screen.getByRole("heading", { level: 3, name: "Grinding Gear Games" })).toBeVisible();
    expect(
      screen.getByRole("link", { name: /^Path of Building Community \(PoE2\)/ }),
    ).toHaveAttribute("href", "https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2");
  });

  it("turns game art off and on with the Use game art switch", () => {
    const preferences = renderAbout();
    const toggle = screen.getByRole("switch", { name: "Use game art" });
    expect(toggle).toBeChecked();

    fireEvent.click(toggle);
    expect(preferences.getState().gameArt).toBe(false);
    fireEvent.click(toggle);

    expect(preferences.getState().gameArt).toBe(true);
  });

  it("renders no Support the project link while no support URL is configured", () => {
    renderAbout();

    expect(screen.queryByRole("link", { name: /Support the project/ })).not.toBeInTheDocument();
  });
});
