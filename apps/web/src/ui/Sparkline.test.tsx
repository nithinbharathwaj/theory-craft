import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { Sparkline } from "./Sparkline.tsx";

const format = (value: number) => value.toLocaleString("en-US");

describe("Sparkline", () => {
  it("shows only the hidden baseline until there are two points", () => {
    const { container } = render(<Sparkline label="Life" values={[65]} format={format} />);

    expect(screen.queryByRole("img")).toBeNull();
    expect(container.firstElementChild).toHaveAttribute("aria-hidden", "true");
  });

  it("names every session value once there are two points or more", () => {
    render(<Sparkline label="Life" values={[65, 1187, 683]} format={format} />);

    expect(screen.getByRole("img")).toHaveAccessibleName("Life this session: 65, 1,187, 683");
  });
});
