import { type KeyboardEvent, useRef, useState } from "react";

const KEYS = {
  vertical: { ArrowDown: 1, ArrowUp: -1 },
  horizontal: { ArrowRight: 1, ArrowLeft: -1 },
} as const;

export interface RovingFocus {
  readonly active: number;
  readonly setActive: (index: number) => void;
  readonly ref: (index: number) => (element: HTMLElement | null) => void;
  readonly move: (event: KeyboardEvent) => boolean;
}

export function useRovingFocus(count: number, axis: keyof typeof KEYS, initial = 0): RovingFocus {
  const [chosen, setActive] = useState(initial);
  const elements = useRef(new Map<number, HTMLElement>());
  const active = Math.min(Math.max(chosen, 0), Math.max(count - 1, 0));

  const focus = (index: number) => {
    setActive(index);
    elements.current.get(index)?.focus();
  };

  return {
    active,
    setActive,
    ref: (index) => (element) => {
      if (element === null) elements.current.delete(index);
      else elements.current.set(index, element);
    },
    move: (event) => {
      if (count === 0) return false;
      const keys: Readonly<Record<string, number>> = KEYS[axis];
      const step = keys[event.key];
      if (step !== undefined) focus((active + step + count) % count);
      else if (event.key === "Home") focus(0);
      else if (event.key === "End") focus(count - 1);
      else return false;
      event.preventDefault();
      return true;
    },
  };
}
