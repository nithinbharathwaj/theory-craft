import { CircleAlert, CircleCheck, Info, TriangleAlert, X } from "lucide-react";
import { type FocusEvent, useEffect, useRef, useState } from "react";
import { type StoreApi, useStore } from "zustand";

import { Button } from "../Button.tsx";
import { cx } from "../cx.ts";
import glass from "../glass.module.css";
import styles from "./Toast.module.css";
import {
  MAX_TOASTS,
  type ToastItem,
  type ToastState,
  isPersistent,
  toastStore,
} from "./toastStore.ts";

export const AUTO_DISMISS_MS = 5000;
export const EXIT_MS = 90;

const ICONS = {
  success: CircleCheck,
  info: Info,
  warning: TriangleAlert,
  error: CircleAlert,
} as const;

interface ToastCardProps {
  readonly item: ToastItem;
  readonly collapsed: boolean;
  readonly dismiss: (id: number) => void;
  readonly setFocused: (id: number | undefined) => void;
}

function focusAfterLeaving(card: HTMLElement): void {
  if (!card.contains(document.activeElement)) return;
  const previous = card.closest("li")?.previousElementSibling?.querySelector("button");
  const target = previous ?? document.getElementById("main");
  target?.focus();
}

function ToastCard({ item, collapsed, dismiss, setFocused }: ToastCardProps) {
  const card = useRef<HTMLDivElement>(null);
  const [hovered, setHovered] = useState(false);
  const [focused, setFocusedHere] = useState(false);
  const [leaving, setLeaving] = useState(false);
  const remaining = useRef(AUTO_DISMISS_MS);
  const persistent = isPersistent(item.tone);

  useEffect(() => {
    if (persistent || hovered || focused || leaving) return;
    const started = Date.now();
    const timer = setTimeout(() => {
      setLeaving(true);
    }, remaining.current);
    return () => {
      clearTimeout(timer);
      remaining.current -= Date.now() - started;
    };
  }, [persistent, hovered, focused, leaving]);

  useEffect(() => {
    if (!leaving) return;
    const timer = setTimeout(() => {
      dismiss(item.id);
    }, EXIT_MS);
    return () => {
      clearTimeout(timer);
    };
  }, [leaving, dismiss, item.id]);

  const leave = () => {
    if (card.current !== null) focusAfterLeaving(card.current);
    setLeaving(true);
  };
  const focus = () => {
    setFocusedHere(true);
    setFocused(item.id);
  };
  const blur = (event: FocusEvent<HTMLDivElement>) => {
    const next = event.relatedTarget;
    if (next instanceof Node && event.currentTarget.contains(next)) return;
    setFocusedHere(false);
    setFocused(undefined);
  };
  const Icon = ICONS[item.tone];
  return (
    <div
      ref={card}
      role={item.tone === "error" ? "alert" : "status"}
      className={cx(
        styles.toast,
        styles[item.tone],
        glass.glassFloat,
        collapsed && styles.collapsed,
        leaving && styles.leaving,
      )}
      onPointerEnter={() => {
        setHovered(true);
      }}
      onPointerLeave={() => {
        setHovered(false);
      }}
      onFocus={focus}
      onBlur={blur}
    >
      <Icon className={styles.icon} size={20} strokeWidth={1.75} aria-hidden="true" />
      <div className={styles.text}>
        <p className={styles.title}>{item.title}</p>
        {item.body !== undefined && <p className={styles.body}>{item.body}</p>}
        {item.action !== undefined && (
          <Button
            variant="ghost"
            size="sm"
            onClick={() => {
              item.action?.onAction();
              leave();
            }}
          >
            {item.action.label}
          </Button>
        )}
      </div>
      <Button
        variant="icon"
        size="sm"
        aria-label="Dismiss notification"
        icon={<X size={16} strokeWidth={1.5} aria-hidden="true" />}
        onClick={leave}
      />
    </div>
  );
}

interface ToastRegionProps {
  readonly store?: StoreApi<ToastState>;
}

export function ToastRegion({ store = toastStore() }: ToastRegionProps) {
  const items = useStore(store, (state) => state.items);
  const dismiss = useStore(store, (state) => state.dismiss);
  const setFocused = useStore(store, (state) => state.setFocused);
  const expandedFrom = items.length - MAX_TOASTS;
  return (
    <section aria-label="Notifications" className={styles.region}>
      <ol className={styles.list} aria-live="polite">
        {items.map((item, index) => (
          <li key={item.id}>
            <ToastCard
              item={item}
              collapsed={index < expandedFrom}
              dismiss={dismiss}
              setFocused={setFocused}
            />
          </li>
        ))}
      </ol>
    </section>
  );
}
