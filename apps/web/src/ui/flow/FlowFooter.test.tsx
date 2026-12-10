import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { FlowFooter } from "./FlowFooter.tsx";

describe("FlowFooter", () => {
  it("submits the step's form from outside it and offers Back", () => {
    const back = vi.fn<() => void>();
    render(
      <FlowFooter
        formId="step-form"
        primary="Next: Details"
        summary={{ title: "Witch", caption: "Next, name your build and set a level" }}
        onBack={back}
      />,
    );

    const group = screen.getByRole("group", { name: "Step actions" });
    expect(screen.getByRole("button", { name: "Next: Details" })).toHaveAttribute(
      "form",
      "step-form",
    );
    expect(screen.getByRole("button", { name: "Next: Details" })).toHaveAttribute("type", "submit");
    screen.getByRole("button", { name: "Back" }).click();
    expect(back).toHaveBeenCalledOnce();
    expect(group).toHaveTextContent("Witch");
  });

  it("has no Back on the first step", () => {
    render(
      <FlowFooter formId="f" primary="Next: Ascendancy" summary={{ caption: "Pick a class" }} />,
    );

    expect(screen.queryByRole("button", { name: "Back" })).toBeNull();
  });
});
