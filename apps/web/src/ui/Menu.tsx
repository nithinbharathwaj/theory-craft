import { ChevronDown } from "lucide-react";
import { type KeyboardEvent, useEffect, useId, useLayoutEffect, useRef, useState } from "react";

import { Button } from "./Button.tsx";
import { cx } from "./cx.ts";
import glass from "./glass.module.css";
import styles from "./Menu.module.css";

export interface MenuItem {
  readonly id: string;
  readonly label: string;
}

export type MenuContent =
  | { readonly kind: "items"; readonly items: readonly MenuItem[] }
  | { readonly kind: "message"; readonly text: string };

interface MenuProps {
  readonly label: string;
  readonly triggerLabel?: string;
  readonly disabled: boolean;
  readonly content: MenuContent;
  readonly onOpen: () => void;
  readonly onSelect: (id: string) => void;
}

function menuItems(menu: HTMLElement | null): HTMLElement[] {
  const found = menu?.querySelectorAll("[role=menuitem]:not([aria-disabled])") ?? [];
  return [...found].filter((item) => item instanceof HTMLElement);
}

function nextIndex(key: string, current: number, count: number): number | undefined {
  switch (key) {
    case "ArrowDown":
      return (current + 1) % count;
    case "ArrowUp":
      return (current - 1 + count) % count;
    case "Home":
      return 0;
    case "End":
      return count - 1;
    default:
      return undefined;
  }
}

export function Menu({ label, triggerLabel, disabled, content, onOpen, onSelect }: MenuProps) {
  const [open, setOpen] = useState(false);
  const triggerId = useId();
  const menuId = useId();
  const root = useRef<HTMLDivElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const items = content.kind === "items" ? content.items : [];

  const focusItem = (index: number) => {
    menuItems(menu.current)[index]?.focus();
  };

  useLayoutEffect(() => {
    if (!open) return;
    (menuItems(menu.current)[0] ?? menu.current)?.focus();
  }, [open, items.length]);

  useEffect(() => {
    if (!open) return undefined;
    const outside = (event: PointerEvent) => {
      if (event.target instanceof Node && root.current?.contains(event.target) !== true) {
        setOpen(false);
      }
    };
    document.addEventListener("pointerdown", outside);
    return () => {
      document.removeEventListener("pointerdown", outside);
    };
  }, [open]);

  const close = () => {
    setOpen(false);
    document.getElementById(triggerId)?.focus();
  };

  const toggle = () => {
    if (!open) onOpen();
    setOpen(!open);
  };

  const onMenuKey = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key === "Escape") {
      event.preventDefault();
      close();
      return;
    }
    if (event.key === "Tab") {
      setOpen(false);
      return;
    }
    const current = menuItems(menu.current).findIndex((item) => item === document.activeElement);
    const next = nextIndex(event.key, current, items.length);
    if (next !== undefined && items.length > 0) {
      event.preventDefault();
      focusItem(next);
      return;
    }
    if (event.key.length === 1) {
      const letter = event.key.toLowerCase();
      const match = items.findIndex((item) => item.label.toLowerCase().startsWith(letter));
      if (match >= 0) focusItem(match);
    }
  };

  return (
    <div ref={root} className={styles.root}>
      <Button
        id={triggerId}
        variant="ghost"
        size="lg"
        disabled={disabled}
        aria-label={triggerLabel}
        aria-haspopup="menu"
        aria-expanded={open}
        aria-controls={menuId}
        trailingIcon={<ChevronDown size={16} strokeWidth={1.5} aria-hidden="true" />}
        onClick={toggle}
        onKeyDown={(event) => {
          if (event.key === "ArrowDown" && !open) {
            event.preventDefault();
            toggle();
          }
        }}
      >
        {label}
      </Button>
      <div
        ref={menu}
        id={menuId}
        role="menu"
        tabIndex={-1}
        aria-labelledby={triggerId}
        hidden={!open}
        className={cx(styles.menu, glass.glassFloat)}
        onKeyDown={onMenuKey}
      >
        {content.kind === "message" ? (
          <div role="menuitem" aria-disabled="true" className={cx(styles.message, "caption")}>
            {content.text}
          </div>
        ) : (
          items.map((item) => (
            <button
              key={item.id}
              type="button"
              role="menuitem"
              tabIndex={-1}
              className={styles.item}
              onClick={() => {
                close();
                onSelect(item.id);
              }}
            >
              {item.label}
            </button>
          ))
        )}
      </div>
    </div>
  );
}
