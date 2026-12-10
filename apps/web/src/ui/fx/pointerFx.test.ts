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
  const frames: (() => void)[] = [];
  document.documentElement.dataset.tilt = "on";
  const uninstall = installPointerFx({
    doc: document,
    limits: LIMITS,
    requestFrame: (callback) => frames.push(callback),
    cancelFrame: () => undefined,
    finePointer: () => fine,
    reducedMotion: () => reduced,
  });
  const runFrames = () => {
    for (const frame of frames.splice(0)) frame();
  };
  return { uninstall, runFrames, frames };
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

    expect(fx.frames).toHaveLength(1);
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

    expect(fx.frames).toHaveLength(0);
  });

  it("does nothing without a fine hovering pointer", () => {
    const hovered = card("spot tilt", 0);
    const fx = setup({ fine: false });
    uninstall = fx.uninstall;

    move(hovered, 150, 25);

    expect(fx.frames).toHaveLength(0);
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

    expect(fx.frames).toHaveLength(0);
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
