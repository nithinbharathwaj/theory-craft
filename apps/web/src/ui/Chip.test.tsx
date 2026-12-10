import { fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { describe, expect, it } from "vitest";

import { Chip } from "./Chip.tsx";

function LevelChip() {
  const [selected, setSelected] = useState(false);
  return (
    <Chip
      kind="pick"
      selected={selected}
      onClick={() => {
        setSelected((s) => !s);
      }}
    >
      Level 90
    </Chip>
  );
}

describe("Chip", () => {
  it("exposes its selection through aria-pressed", () => {
    render(<LevelChip />);
    const chip = screen.getByRole("button", { name: "Level 90" });
    expect(chip).toHaveAttribute("aria-pressed", "false");

    fireEvent.click(chip);

    expect(chip).toHaveAttribute("aria-pressed", "true");
  });

  it.each([
    ["filter", 1],
    ["pick", 0],
  ] as const)("a selected %s chip shows %i check icons", (kind, icons) => {
    const { container } = render(
      <Chip kind={kind} selected>
        Life
      </Chip>,
    );

    expect(container.querySelectorAll("svg")).toHaveLength(icons);
  });
});
