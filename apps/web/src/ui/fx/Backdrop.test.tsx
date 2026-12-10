import { render } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { Backdrop } from "./Backdrop.tsx";
import css from "./Backdrop.module.css?raw";

function mediaBlock(query: string): string {
  const start = css.indexOf(`@media ${query} {`);
  if (start < 0) return "";
  const end = css.indexOf("\n}\n", start);
  return css.slice(start, end);
}

describe("Backdrop", () => {
  it("is hidden from assistive technology", () => {
    const { container } = render(<Backdrop />);

    expect(container.firstElementChild).toHaveAttribute("aria-hidden", "true");
  });

  it("takes the hidden attribute on routes that opt out", () => {
    const { container } = render(<Backdrop hidden />);

    expect(container.firstElementChild).not.toBeVisible();
  });

  it.each(["(forced-colors: active)", "print"])("renders nothing under %s", (query) => {
    expect(mediaBlock(query)).toMatch(/\.backdrop \{\s*display: none;\s*\}/);
  });

  it("stops the drift under the motion switch, and under the media query only without it", () => {
    expect(mediaBlock("(prefers-reduced-motion: reduce)")).toMatch(
      /:root:not\(\[data-motion\]\) \.gold \{\s*animation: none;/,
    );
    expect(css).toMatch(/:root\[data-motion="reduce"\] \.gold \{\s*animation: none;/);
  });
});
