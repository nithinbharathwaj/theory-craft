import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { EngineError } from "../engine/EngineError.ts";
import { BuildStoreProvider, createBuildStore } from "../stores/build.tsx";
import { fakeEngine } from "../test/fakeEngine.ts";
import { StatusBar } from "./StatusBar.tsx";

describe("StatusBar", () => {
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
});
