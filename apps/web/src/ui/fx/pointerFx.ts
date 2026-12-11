import fx from "./fx.module.css";

export interface HoverLimits {
  readonly tiltDeg: number;
  readonly parallaxPx: number;
}

export interface PointerFxDeps {
  readonly doc: Document;
  readonly limits: HoverLimits;
  readonly requestFrame: (callback: () => void) => number;
  readonly cancelFrame: (handle: number) => void;
  readonly finePointer: () => boolean;
}

interface Frame {
  readonly target: EventTarget | null;
  readonly x: number;
  readonly y: number;
}

const MOTION_PROPERTIES = ["--rx", "--ry", "--px", "--py"] as const;
const TILTING = fx.tilting ?? "tilting";

/** Read the hover tilt and parallax limits from the token custom properties; 0 when unset. */
export function readHoverLimits(style: Pick<CSSStyleDeclaration, "getPropertyValue">): HoverLimits {
  const read = (name: string) => {
    const value = Number.parseFloat(style.getPropertyValue(name));
    return Number.isFinite(value) ? Math.abs(value) : 0;
  };
  return {
    tiltDeg: read("--tc-effect-hover-tiltDeg"),
    parallaxPx: read("--tc-effect-hover-parallaxPx"),
  };
}

function clampUnit(value: number): number {
  return Math.min(1, Math.max(-1, value));
}

function reset(card: HTMLElement): void {
  for (const name of MOTION_PROPERTIES) card.style.removeProperty(name);
  card.classList.remove(TILTING);
}

/** Install the one pointer listener for every card and return its cleanup. Ignores touch, pen and non-fine pointers. */
export function installPointerFx(deps: PointerFxDeps): () => void {
  const { doc, limits, requestFrame, cancelFrame, finePointer } = deps;
  const root = doc.documentElement;
  let card: HTMLElement | undefined;
  let rect: DOMRect | undefined;
  let pending: Frame | undefined;
  let handle: number | undefined;

  const cancelPending = () => {
    pending = undefined;
    if (handle !== undefined) cancelFrame(handle);
    handle = undefined;
  };

  const leave = () => {
    if (card !== undefined) reset(card);
    card = undefined;
    rect = undefined;
  };

  const flush = () => {
    handle = undefined;
    const frame = pending;
    pending = undefined;
    if (frame === undefined) return;
    const hit = frame.target instanceof Element ? frame.target.closest("[data-fx]") : null;
    const next = hit instanceof HTMLElement ? hit : undefined;
    if (next !== card) {
      leave();
      card = next;
    }
    if (card === undefined) return;
    rect ??= card.getBoundingClientRect();
    const x = frame.x - rect.left;
    const y = frame.y - rect.top;
    card.style.setProperty("--mx", `${x.toFixed(1)}px`);
    card.style.setProperty("--my", `${y.toFixed(1)}px`);
    if (root.dataset.motion === "reduce" || rect.width === 0 || rect.height === 0) return;
    const nx = clampUnit((x / rect.width) * 2 - 1);
    const ny = clampUnit((y / rect.height) * 2 - 1);
    const effects = (card.dataset.fx ?? "").split(/\s+/);
    if (effects.includes("tilt") && root.dataset.tilt === "on") {
      card.classList.add(TILTING);
      card.style.setProperty("--rx", `${(-ny * limits.tiltDeg).toFixed(2)}deg`);
      card.style.setProperty("--ry", `${(nx * limits.tiltDeg).toFixed(2)}deg`);
    }
    if (effects.includes("parallax")) {
      card.style.setProperty("--px", `${(-nx * limits.parallaxPx).toFixed(1)}px`);
      card.style.setProperty("--py", `${(-ny * limits.parallaxPx).toFixed(1)}px`);
    }
  };

  const onMove = (event: PointerEvent) => {
    if (event.pointerType !== "mouse" || !finePointer()) return;
    pending = { target: event.target, x: event.clientX, y: event.clientY };
    handle ??= requestFrame(flush);
  };
  const onOut = (event: PointerEvent) => {
    if (event.relatedTarget !== null) return;
    cancelPending();
    leave();
  };

  const passive = { passive: true } as const;
  doc.addEventListener("pointermove", onMove, passive);
  doc.addEventListener("pointerout", onOut, passive);
  doc.addEventListener("scroll", leave, { passive: true, capture: true });
  return () => {
    doc.removeEventListener("pointermove", onMove);
    doc.removeEventListener("pointerout", onOut);
    doc.removeEventListener("scroll", leave, { capture: true });
    cancelPending();
    leave();
  };
}

/** Install pointer effects with the browser's `document`, `requestAnimationFrame` and `(pointer: fine)` query. */
export function installBrowserPointerFx(): () => void {
  const root = document.documentElement;
  const fine = window.matchMedia("(hover: hover) and (pointer: fine)");
  return installPointerFx({
    doc: document,
    limits: readHoverLimits(getComputedStyle(root)),
    requestFrame: (callback) => window.requestAnimationFrame(callback),
    cancelFrame: (handle) => {
      window.cancelAnimationFrame(handle);
    },
    finePointer: () => fine.matches,
  });
}
