import { CircleAlert, CircleCheck, Info, TriangleAlert, X } from "lucide-react";
import { type FocusEvent, useEffect, useRef, useState } from "react";
import { type StoreApi, useStore } from "zustand";

import { Button } from "../Button.tsx";
import { cx } from "../cx.ts";
import glass from "../glass.module.css";
import styles from "./Toast.module.css";
import { type ToastItem, type ToastState, toastStore } from "./toastStore.ts";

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
  readonly dismiss: (id: number) => void;
}

function ToastCard({ item, dismiss }: ToastCardProps) {
  const [hovered, setHovered] = useState(false);
  const [focused, setFocused] = useState(false);
  const [leaving, setLeaving] = useState(false);
  const remaining = useRef(AUTO_DISMISS_MS);
  const persistent = item.tone === "warning" || item.tone === "error";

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

  const blur = (event: FocusEvent<HTMLLIElement>) => {
    const next = event.relatedTarget;
    if (!(next instanceof Node && event.currentTarget.contains(next))) setFocused(false);
  };
  const Icon = ICONS[item.tone];
  return (
    <li
      role={item.tone === "error" ? "alert" : "status"}
      className={cx(styles.toast, styles[item.tone], glass.glassFloat, leaving && styles.leaving)}
      onPointerEnter={() => {
        setHovered(true);
      }}
      onPointerLeave={() => {
        setHovered(false);
      }}
      onFocus={() => {
        setFocused(true);
      }}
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
              setLeaving(true);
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
        onClick={() => {
          setLeaving(true);
        }}
      />
    </li>
  );
}

interface ToastRegionProps {
  readonly store?: StoreApi<ToastState>;
}

export function ToastRegion({ store = toastStore() }: ToastRegionProps) {
  const items = useStore(store, (state) => state.items);
  const dismiss = useStore(store, (state) => state.dismiss);
  if (items.length === 0) return null;
  return (
    <section aria-label="Notifications" className={styles.region}>
      <ol className={styles.list}>
        {items.map((item) => (
          <ToastCard key={item.id} item={item} dismiss={dismiss} />
        ))}
      </ol>
    </section>
  );
}
