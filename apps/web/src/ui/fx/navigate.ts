import { useCallback, useRef } from "react";
import { flushSync } from "react-dom";
import { type NavigateOptions, type To, useNavigate } from "react-router";

import styles from "./navigate.module.css";

const ENTER = styles.enter ?? "enter";

/** Run `update` inside a view transition when motion is full, else replay the page-enter class on `#main`. */
export function transitionUpdate(update: () => void, doc: Document): ViewTransition | undefined {
  if (doc.documentElement.dataset.motion === "full" && "startViewTransition" in doc) {
    const transition = doc.startViewTransition(() => {
      flushSync(update);
    });
    transition.ready.catch(() => undefined);
    return transition;
  }
  flushSync(update);
  const main = doc.getElementById("main");
  if (main !== null) {
    main.classList.remove(ENTER);
    main.getBoundingClientRect();
    main.classList.add(ENTER);
  }
  return undefined;
}

export type TransitionNavigate = (to: To | number, options?: NavigateOptions) => void;

/** Return a `navigate` that animates the route change and skips a transition still running. */
export function useTransitionNavigate(): TransitionNavigate {
  const navigate = useNavigate();
  const running = useRef<ViewTransition | undefined>(undefined);
  return useCallback(
    (to, options) => {
      running.current?.skipTransition();
      running.current = transitionUpdate(() => {
        const done = typeof to === "number" ? navigate(to) : navigate(to, options);
        if (done instanceof Promise) done.catch(reportError);
      }, document);
    },
    [navigate],
  );
}
