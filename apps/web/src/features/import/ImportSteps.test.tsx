import { render, screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { ImportSteps } from "./ImportSteps.tsx";

describe("ImportSteps", () => {
  it("marks every step done once the import has finished", () => {
    render(<ImportSteps progress="done" />);
    const steps = screen.getByRole("list", { name: "Import progress" });

    expect(
      within(steps)
        .getAllByRole("listitem")
        .map((step) => step.textContent),
    ).toEqual(["Decoding, done", "Reading build, done", "Calculating, done"]);
    expect(steps).toHaveAttribute("aria-busy", "false");
  });
});
