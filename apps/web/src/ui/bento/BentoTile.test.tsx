import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { BentoGrid, BentoTile } from "./BentoTile.tsx";

describe("BentoTile", () => {
  it("is a region named by its h2 with the aside in the header", () => {
    render(
      <BentoGrid>
        <BentoTile span="half" title="Diagnostics" aside={<span>0 problems</span>}>
          <p>Body</p>
        </BentoTile>
      </BentoGrid>,
    );

    const tile = screen.getByRole("region", { name: "Diagnostics" });
    expect(tile).toHaveTextContent("Diagnostics0 problemsBody");
    expect(tile).not.toHaveAttribute("aria-busy");
  });

  it("can be named by a heading in its body", () => {
    render(
      <BentoTile span="hero" labelledBy="name">
        <h1 id="name">Fire witch</h1>
      </BentoTile>,
    );

    expect(screen.getByRole("region", { name: "Fire witch" })).toBeInTheDocument();
  });

  it("keeps the title but replaces the body and aside with a busy skeleton while loading", () => {
    render(
      <BentoTile span="quarter" title="Attributes" aside={<span>aside</span>} loading>
        <p>Body</p>
      </BentoTile>,
    );

    const tile = screen.getByRole("region", { name: "Attributes" });
    expect(tile).toHaveAttribute("aria-busy", "true");
    expect(tile).toHaveTextContent("AttributesLoading");
  });
});
