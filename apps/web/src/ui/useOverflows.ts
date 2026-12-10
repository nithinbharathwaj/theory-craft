import { type RefObject, useLayoutEffect, useState } from "react";

/**
 * Report whether `outer` content is taller than its box, re-measured when either element resizes.
 * `inner` is the content wrapper that is observed.
 */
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
