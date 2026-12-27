import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { buildTreeModel } from "./render/model.ts";
import { TreeCanvas } from "./TreeCanvas.tsx";

const model = buildTreeModel(
  [
    {
      id: 1,
      position: { x: 0, y: 0 },
      kind: "small",
      hasEffectArt: false,
      group: 1,
      name: "Node",
      ascendancy: null,
      art: { icon: null, overlay: null, effect: null },
      unlockConstraint: [],
      classes: [],
    },
  ],
  [],
);

describe("TreeCanvas", () => {
  it("says why when the browser has no WebGL 2", async () => {
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(null);

    render(<TreeCanvas model={model} allocated={new Set()} />);

    expect(await screen.findByRole("status")).toHaveTextContent(
      "This browser can't draw the passive tree because WebGL 2 is unavailable.",
    );
    expect(screen.queryByRole("application", { name: "Passive tree" })).not.toBeInTheDocument();
  });
});
