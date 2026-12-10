import { afterEach, describe, expect, it, vi } from "vitest";

import { installPointerFx, readHoverLimits } from "./pointerFx.ts";

const LIMITS = { tiltDeg: 4, parallaxPx: 6 };

function card(fx: string, left: number): HTMLElement {
  const element = document.createElement("div");
  element.dataset.fx = fx;
  element.append(document.createElement("span"));
  vi.spyOn(element, "getBoundingClientRect").mockReturnValue(new DOMRect(left, 0, 200, 100));
  document.body.append(element);
  return element;
}

function setup({ reduced = false, fine = true } = {}) {
  const frames = new Map<number, () => void>();
  let nextHandle = 1;
  document.documentElement.dataset.tilt = "on";
  document.documentElement.dataset.motion = reduced ? "reduce" : "full";
  const uninstall = installPointerFx({
    doc: document,
    limits: LIMITS,
    requestFrame: (callback) => {
      frames.set(nextHandle, callback);
      return nextHandle++;
    },
    cancelFrame: (handle) => {
      frames.delete(handle);
    },
    finePointer: () => fine,
  });
  const runFrames = () => {
    const due = [...frames.values()];
    frames.clear();
    for (const frame of due) frame();
  };
  return { uninstall, runFrames, pending: () => frames.size };
}

function move(target: Element, x: number, y: number, pointerType = "mouse") {
  target.dispatchEvent(
    new PointerEvent("pointermove", { pointerType, clientX: x, clientY: y, bubbles: true }),
  );
}

function motionProperties(element: HTMLElement) {
  return ["--mx", "--my", "--rx", "--ry", "--px", "--py"].map((name) =>
    element.style.getPropertyValue(name),
  );
}

let uninstall: (() => void) | undefined;

afterEach(() => {
  uninstall?.();
  uninstall = undefined;
  document.body.replaceChildren();
});

describe("installPointerFx", () => {
  it("writes the pointer position, tilt and parallax on the hovered card only", () => {
    const hovered = card("spot tilt parallax", 0);
    const other = card("spot tilt parallax", 300);
    const fx = setup();
    uninstall = fx.uninstall;

    move(hovered.firstElementChild ?? hovered, 150, 25);
    fx.runFrames();

    expect(motionProperties(hovered)).toEqual([
      "150.0px",
      "25.0px",
      "2.00deg",
      "2.00deg",
      "-3.0px",
      "3.0px",
    ]);
    expect(hovered.className).toMatch(/tilting/);
    expect(motionProperties(other)).toEqual(["", "", "", "", "", ""]);
  });

  it("coalesces the moves within one frame into a single write", () => {
    const hovered = card("spot", 0);
    const fx = setup();
    uninstall = fx.uninstall;

    move(hovered, 10, 10);
    move(hovered, 20, 30);

    expect(fx.pending()).toBe(1);
    fx.runFrames();
    expect(hovered.style.getPropertyValue("--mx")).toBe("20.0px");
  });

  it("resets tilt and parallax when the pointer leaves the card", () => {
    const hovered = card("tilt parallax", 0);
    const fx = setup();
    uninstall = fx.uninstall;
    move(hovered, 150, 25);
    fx.runFrames();

    move(document.body, 500, 500);
    fx.runFrames();

    expect(motionProperties(hovered).slice(2)).toEqual(["", "", "", ""]);
    expect(hovered.className).not.toMatch(/tilting/);
  });

  it.each(["touch", "pen"])("ignores %s pointers", (pointerType) => {
    const hovered = card("spot tilt", 0);
    const fx = setup();
    uninstall = fx.uninstall;

    move(hovered, 150, 25, pointerType);

    expect(fx.pending()).toBe(0);
  });

  it("does nothing without a fine hovering pointer", () => {
    const hovered = card("spot tilt", 0);
    const fx = setup({ fine: false });
    uninstall = fx.uninstall;

    move(hovered, 150, 25);

    expect(fx.pending()).toBe(0);
  });

  it("writes only the pointer position under reduced motion", () => {
    const hovered = card("spot tilt parallax", 0);
    const fx = setup({ reduced: true });
    uninstall = fx.uninstall;

    move(hovered, 150, 25);
    fx.runFrames();

    expect(motionProperties(hovered)).toEqual(["150.0px", "25.0px", "", "", "", ""]);
    expect(hovered.className).not.toMatch(/tilting/);
  });

  it("skips tilt when the tilt setting is off", () => {
    const hovered = card("tilt", 0);
    const fx = setup();
    uninstall = fx.uninstall;
    document.documentElement.dataset.tilt = "off";

    move(hovered, 150, 25);
    fx.runFrames();

    expect(hovered.style.getPropertyValue("--rx")).toBe("");
  });

  it("clamps tilt and parallax to the hover limits beyond the card's edge", () => {
    const hovered = card("tilt parallax", 0);
    const fx = setup();
    uninstall = fx.uninstall;

    move(hovered, -400, 900);
    fx.runFrames();

    expect(motionProperties(hovered).slice(2)).toEqual(["-4.00deg", "-4.00deg", "6.0px", "-6.0px"]);
  });

  it("stops listening once uninstalled", () => {
    const hovered = card("spot", 0);
    const fx = setup();
    fx.uninstall();

    move(hovered, 150, 25);

    expect(fx.pending()).toBe(0);
  });

  it("cancels a pending frame and resets the card when uninstalled", () => {
    const hovered = card("tilt parallax", 0);
    const fx = setup();
    move(hovered, 150, 25);
    fx.runFrames();
    move(hovered, 20, 80);

    fx.uninstall();
    fx.runFrames();

    expect(fx.pending()).toBe(0);
    expect(motionProperties(hovered).slice(2)).toEqual(["", "", "", ""]);
  });

  it("resets the card when the pointer leaves the window with a frame pending", () => {
    const hovered = card("tilt parallax", 0);
    const fx = setup();
    uninstall = fx.uninstall;
    move(hovered, 150, 25);
    fx.runFrames();
    move(hovered, 20, 80);

    hovered.dispatchEvent(
      new PointerEvent("pointerout", { pointerType: "mouse", relatedTarget: null, bubbles: true }),
    );
    fx.runFrames();

    expect(fx.pending()).toBe(0);
    expect(motionProperties(hovered).slice(2)).toEqual(["", "", "", ""]);
    expect(hovered.className).not.toMatch(/tilting/);
  });

  it("resets the hovered card on scroll and measures it again on the next move", () => {
    const hovered = card("tilt parallax", 0);
    const fx = setup();
    uninstall = fx.uninstall;
    move(hovered, 150, 25);
    fx.runFrames();

    document.dispatchEvent(new Event("scroll"));

    expect(motionProperties(hovered).slice(2)).toEqual(["", "", "", ""]);
    vi.spyOn(hovered, "getBoundingClientRect").mockReturnValue(new DOMRect(100, 0, 200, 100));
    move(hovered, 250, 25);
    fx.runFrames();
    expect(hovered.style.getPropertyValue("--mx")).toBe("150.0px");
  });
});

describe("readHoverLimits", () => {
  it("reads the tilt and parallax limits from the hover tokens", () => {
    const style = document.createElement("div").style;
    style.setProperty("--tc-effect-hover-tiltDeg", "4deg");
    style.setProperty("--tc-effect-hover-parallaxPx", "6px");

    expect(readHoverLimits(style)).toEqual(LIMITS);
  });
});
