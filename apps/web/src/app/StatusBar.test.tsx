import { act, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { EngineError } from "../engine/EngineError.ts";
import { BuildStoreProvider, type EngineStatus, createBuildStore } from "../stores/build.tsx";
import { fakeEngine } from "../test/fakeEngine.ts";
import { StatusBar } from "./StatusBar.tsx";

describe("StatusBar", () => {
  it.each<[EngineStatus, number, string]>([
    ["starting", 0, "Starting engine…"],
    ["calculating", 0, "Calculating…"],
    ["unavailable", 0, "Engine unavailable"],
    ["ready", 0, "Engine ready"],
    ["ready", 1, "Engine restarted"],
  ])("reads the %s engine after %i restarts as %s", (engineStatus, restarts, label) => {
    const store = createBuildStore({ engine: fakeEngine() });
    store.setState({ engineStatus, restarts });

    render(
      <BuildStoreProvider store={store}>
        <StatusBar />
      </BuildStoreProvider>,
    );

    expect(screen.getByRole("status")).toHaveTextContent(new RegExp(`^${label}$`));
  });

  it("reads Engine restarted after a calculation crashes the worker", async () => {
    const crashed = new EngineError({ source: "worker", kind: "crashed" });
    const engine = { ...fakeEngine({ calculate: () => Promise.reject(crashed) }), restarts: 1 };
    const store = createBuildStore({ engine });
    await store
      .getState()
      .importBuild({ format: "code", text: "eJw" })
      .catch(() => undefined);

    render(
      <BuildStoreProvider store={store}>
        <StatusBar />
      </BuildStoreProvider>,
    );

    expect(screen.getByRole("status")).toHaveTextContent("Engine restarted");
  });

  it("shows Offline while the browser is offline and hides it once back online", () => {
    const onLine = vi.spyOn(navigator, "onLine", "get").mockReturnValue(false);
    render(
      <BuildStoreProvider store={createBuildStore({ engine: fakeEngine() })}>
        <StatusBar />
      </BuildStoreProvider>,
    );
    expect(screen.getByText("Offline")).toBeInTheDocument();

    onLine.mockReturnValue(true);
    act(() => {
      window.dispatchEvent(new Event("online"));
    });

    expect(screen.queryByText("Offline")).not.toBeInTheDocument();
  });
});
