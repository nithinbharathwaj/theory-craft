import { afterEach, describe, expect, it, vi } from "vitest";

import { transitionUpdate } from "./navigate.ts";
import styles from "./navigate.module.css";

function fakeTransition(): ViewTransition {
  return {
    ready: Promise.resolve(),
    finished: Promise.resolve(),
    updateCallbackDone: Promise.resolve(),
    types: new Set(),
    skipTransition: () => undefined,
  };
}

afterEach(() => {
  Reflect.deleteProperty(document, "startViewTransition");
  delete document.documentElement.dataset.motion;
  document.body.replaceChildren();
});

describe("transitionUpdate", () => {
  it("runs the update inside a view transition when motion is full", () => {
    const start = vi.fn((update: () => void) => {
      update();
      return fakeTransition();
    });
    Object.defineProperty(document, "startViewTransition", { value: start, configurable: true });
    document.documentElement.dataset.motion = "full";
    const update = vi.fn();

    transitionUpdate(update, document);

    expect(start).toHaveBeenCalledOnce();
    expect(update).toHaveBeenCalledOnce();
  });

  it("updates at once and replays the enter animation on main under reduced motion", () => {
    const start = vi.fn();
    Object.defineProperty(document, "startViewTransition", { value: start, configurable: true });
    document.documentElement.dataset.motion = "reduce";
    const main = document.createElement("main");
    main.id = "main";
    document.body.append(main);
    const update = vi.fn();

    expect(transitionUpdate(update, document)).toBeUndefined();

    expect(start).not.toHaveBeenCalled();
    expect(update).toHaveBeenCalledOnce();
    expect(main.classList.contains(styles.enter ?? "")).toBe(true);
  });
});
