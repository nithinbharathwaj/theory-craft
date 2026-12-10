import { render, screen, within } from "@testing-library/react";
import { MemoryRouter } from "react-router";
import { describe, expect, it } from "vitest";

import { Stepper } from "./Stepper.tsx";

const STEPS = [
  { label: "Class", to: "/new/class" },
  { label: "Ascendancy", to: "/new/ascendancy?class=witch" },
  { label: "Details", to: "/new/details?class=witch", optional: true },
] as const;

function renderStepper(current: number) {
  render(
    <MemoryRouter>
      <Stepper steps={STEPS} current={current} />
    </MemoryRouter>,
  );
  return screen.getByRole("list", { name: "Steps" });
}

describe("Stepper", () => {
  it("names each step by its number, label and state", () => {
    const list = renderStepper(1);

    expect(
      within(list)
        .getAllByRole("listitem")
        .map((item) => item.textContent),
    ).toEqual([
      expect.stringContaining("Step 1 of 3, Class, completed"),
      expect.stringContaining("Step 2 of 3, Ascendancy, current"),
      expect.stringContaining("Step 3 of 3, Details, not started"),
    ]);
  });

  it("links completed steps only and marks the current one", () => {
    const list = renderStepper(1);

    const links = within(list).getAllByRole("link");
    expect(links).toHaveLength(1);
    expect(links[0]).toHaveAccessibleName("Step 1 of 3, Class, completed");
    expect(links[0]).toHaveAttribute("href", "/new/class");
    expect(within(list).getAllByRole("listitem")[1]).toHaveAttribute("aria-current", "step");
  });

  it("keeps the connectors out of the list's items", () => {
    const list = renderStepper(0);

    expect(within(list).getAllByRole("listitem")).toHaveLength(3);
    expect(list.querySelectorAll('li[aria-hidden="true"]')).toHaveLength(2);
  });
});
