import { fireEvent, render, screen } from "@testing-library/react";
import { createRef, useState } from "react";
import { describe, expect, it } from "vitest";

import { WITCH } from "../../test/fakeEngine.ts";
import { DetailsStep } from "./DetailsStep.tsx";

function Harness({ level }: { readonly level: string }) {
  const [levelText, setLevelText] = useState(level);
  return (
    <DetailsStep
      formId="details"
      cls={WITCH}
      ascendancy={null}
      name="Witch build"
      levelText={levelText}
      errors={{}}
      busy={false}
      mock
      banner={undefined}
      nameRef={createRef()}
      levelRef={createRef()}
      onName={() => undefined}
      onLevel={setLevelText}
      onSubmit={() => undefined}
    />
  );
}

describe("DetailsStep", () => {
  it("steps the level with the keyboard within 1 to 100", () => {
    render(<Harness level="95" />);
    const level = screen.getByRole("textbox", { name: "Character level" });

    fireEvent.keyDown(level, { key: "PageUp" });
    expect(level).toHaveValue("100");
    fireEvent.keyDown(level, { key: "ArrowDown", shiftKey: true });
    expect(level).toHaveValue("90");
    fireEvent.keyDown(level, { key: "Home" });
    expect(level).toHaveValue("1");
  });

  it("selects the quick-pick chip that matches the level", () => {
    render(<Harness level="50" />);

    fireEvent.click(screen.getByRole("button", { name: "90" }));

    expect(screen.getByRole("textbox", { name: "Character level" })).toHaveValue("90");
    expect(screen.getByRole("button", { name: "90" })).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByRole("button", { name: "50" })).toHaveAttribute("aria-pressed", "false");
  });
});
