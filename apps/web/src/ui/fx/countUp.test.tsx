import { render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";

import { BROWSER_COUNT_UP, type CountUpDeps, countUp, glide, useCountUp } from "./countUp.ts";

const format = (value: number) => value.toLocaleString("en-US");

function fakeFrames(durationMs = 640) {
  const queue = new Map<number, (time: number) => void>();
  let nextHandle = 1;
  const deps: CountUpDeps = {
    requestFrame: (callback) => {
      queue.set(nextHandle, callback);
      return nextHandle++;
    },
    cancelFrame: (handle) => {
      queue.delete(handle);
    },
    durationMs: () => durationMs,
  };
  const frame = (time: number) => {
    const callbacks = [...queue.values()];
    queue.clear();
    for (const callback of callbacks) callback(time);
  };
  return { deps, frame, pending: () => queue.size };
}

interface FigureProps {
  readonly value: number;
  readonly deps: CountUpDeps;
  readonly unit?: string;
}

function Figure({ value, deps, unit = "" }: FigureProps) {
  const ref = useCountUp<HTMLSpanElement>(value, (n) => `${format(n)}${unit}`, {
    formatKey: unit,
    deps,
  });
  return <span data-testid="figure" ref={ref} />;
}

describe("countUp", () => {
  it("eases towards the target and ends on its exact value", () => {
    const element = document.createElement("span");
    const { deps, frame } = fakeFrames();

    countUp(element, 65, 1187.5, format, deps);
    frame(0);
    expect(element.textContent).toBe("65");
    expect(element).toHaveAttribute("aria-hidden", "true");

    frame(64);
    expect(element.textContent).toBe(format(Math.round(65 + 1122.5 * glide(0.1))));

    frame(640);
    expect(element.textContent).toBe("1,187.5");
    expect(element).not.toHaveAttribute("aria-hidden");
  });

  it("swaps at once when the duration is zero, as under reduced motion", () => {
    const element = document.createElement("span");
    const { deps, pending } = fakeFrames(0);

    countUp(element, 65, 1187, format, deps);

    expect(element.textContent).toBe("1,187");
    expect(pending()).toBe(0);
  });
});

describe("useCountUp", () => {
  it("shows the first value as is", () => {
    const { deps, pending } = fakeFrames();

    render(<Figure value={1187} deps={deps} />);

    expect(screen.getByTestId("figure")).toHaveTextContent("1,187");
    expect(pending()).toBe(0);
  });

  it("restarts a new change from the value currently shown", () => {
    const { deps, frame, pending } = fakeFrames();
    const { rerender } = render(<Figure value={0} deps={deps} />);
    const figure = screen.getByTestId("figure");

    rerender(<Figure value={1000} deps={deps} />);
    frame(0);
    frame(64);
    const shown = Math.round(1000 * glide(0.1));
    expect(figure).toHaveTextContent(format(shown));

    rerender(<Figure value={2000} deps={deps} />);
    expect(pending()).toBe(1);
    frame(100);
    expect(figure).toHaveTextContent(format(shown));
    frame(740);
    expect(figure).toHaveTextContent("2,000");
  });

  it("animates with an inline format and swaps at once when the format key changes", () => {
    const { deps, frame, pending } = fakeFrames();
    const { rerender } = render(<Figure value={0} deps={deps} />);
    const figure = screen.getByTestId("figure");

    rerender(<Figure value={1000} deps={deps} />);
    rerender(<Figure value={1000} deps={deps} />);
    expect(pending()).toBe(1);
    frame(0);
    frame(64);
    expect(figure).toHaveTextContent(format(Math.round(1000 * glide(0.1))));

    rerender(<Figure value={1000} deps={deps} unit="%" />);
    expect(figure).toHaveTextContent("1,000%");
    expect(pending()).toBe(0);
  });

  it("swaps at once under reduced motion", () => {
    const { deps, pending } = fakeFrames(0);
    const { rerender } = render(<Figure value={0} deps={deps} />);

    rerender(<Figure value={1000} deps={deps} />);

    expect(screen.getByTestId("figure")).toHaveTextContent("1,000");
    expect(pending()).toBe(0);
  });
});

describe("BROWSER_COUNT_UP", () => {
  afterEach(() => {
    document.documentElement.style.removeProperty("--tc-motion-duration-countUp");
  });

  it.each([
    ["640ms", 640],
    ["0ms", 0],
    ["0.5s", 500],
  ])("reads a countUp duration of %s as %i ms", (value, ms) => {
    document.documentElement.style.setProperty("--tc-motion-duration-countUp", value);

    expect(BROWSER_COUNT_UP.durationMs()).toBe(ms);
  });
});
