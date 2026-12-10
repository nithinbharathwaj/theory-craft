import { type RefObject, useLayoutEffect, useState } from "react";

export function useOverflows(
  outer: RefObject<HTMLElement | null>,
  inner: RefObject<HTMLElement | null>,
): boolean {
  const [overflows, setOverflows] = useState(false);
  useLayoutEffect(() => {
    const element = outer.current;
    const content = inner.current;
    if (element === null || content === null) return undefined;
    const measure = () => {
      setOverflows(element.scrollHeight > element.clientHeight);
    };
    measure();
    if (typeof ResizeObserver === "undefined") return undefined;
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    observer.observe(content);
    return () => {
      observer.disconnect();
    };
  }, [outer, inner]);
  return overflows;
}
