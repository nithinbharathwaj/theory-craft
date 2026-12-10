import { type RefObject, useEffect, useLayoutEffect, useRef } from "react";

export type Format = (value: number) => string;

export interface CountUpDeps {
  readonly requestFrame: (callback: (time: number) => void) => number;
  readonly cancelFrame: (handle: number) => void;
  readonly durationMs: () => number;
}

export interface CountUp {
  readonly shown: () => number;
  readonly cancel: () => void;
}

export function glide(t: number): number {
  return t >= 1 ? 1 : 1 - 2 ** (-10 * t);
}

export function countUp(
  element: HTMLElement,
  from: number,
  to: number,
  format: Format,
  deps: CountUpDeps,
): CountUp {
  const duration = deps.durationMs();
  let shown = from;
  let handle: number | undefined;
  const finish = () => {
    shown = to;
    handle = undefined;
    element.textContent = format(to);
    element.removeAttribute("aria-hidden");
  };
  if (from === to || duration <= 0) {
    finish();
  } else {
    let start: number | undefined;
    const step = (time: number) => {
      start ??= time;
      const t = (time - start) / duration;
      if (t >= 1) {
        finish();
        return;
      }
      shown = from + (to - from) * glide(t);
      element.textContent = format(Math.round(shown));
      handle = deps.requestFrame(step);
    };
    element.setAttribute("aria-hidden", "true");
    handle = deps.requestFrame(step);
  }
  return {
    shown: () => shown,
    cancel: () => {
      if (handle !== undefined) deps.cancelFrame(handle);
      handle = undefined;
      element.removeAttribute("aria-hidden");
    },
  };
}

function cssDurationMs(name: string): number {
  const value = getComputedStyle(document.documentElement).getPropertyValue(name).trim();
  const ms = Number.parseFloat(value);
  if (!Number.isFinite(ms)) return 0;
  return value.endsWith("ms") ? ms : ms * 1000;
}

export const BROWSER_COUNT_UP: CountUpDeps = {
  requestFrame: (callback) => window.requestAnimationFrame(callback),
  cancelFrame: (handle) => {
    window.cancelAnimationFrame(handle);
  },
  durationMs: () => cssDurationMs("--tc-motion-duration-countUp"),
};

export interface CountUpOptions {
  readonly formatKey?: string;
  readonly deps?: CountUpDeps;
}

export function useCountUp<E extends HTMLElement>(
  value: number,
  format: Format,
  { formatKey = "", deps = BROWSER_COUNT_UP }: CountUpOptions = {},
): RefObject<E | null> {
  const ref = useRef<E>(null);
  const latestFormat = useRef(format);
  const running = useRef<CountUp>(undefined);
  const committed = useRef<{ readonly value: number; readonly formatKey: string }>(undefined);

  useLayoutEffect(() => {
    latestFormat.current = format;
  });

  useLayoutEffect(() => {
    const element = ref.current;
    if (element === null) return;
    const previous = committed.current;
    const from = running.current?.shown() ?? previous?.value ?? value;
    running.current?.cancel();
    const instant = previous?.formatKey !== formatKey;
    const show = (n: number) => latestFormat.current(n);
    running.current = countUp(element, instant ? value : from, value, show, deps);
    committed.current = { value, formatKey };
  }, [value, formatKey, deps]);

  useEffect(
    () => () => {
      running.current?.cancel();
    },
    [],
  );

  return ref;
}
