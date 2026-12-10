import { Search } from "lucide-react";
import { type KeyboardEvent, useEffect, useId, useRef, useState } from "react";

import type { ClassInfo } from "../../engine/contract.ts";
import { useBuildStore } from "../../stores/build.tsx";
import { cx } from "../../ui/cx.ts";
import glass from "../../ui/glass.module.css";
import { Kbd } from "../../ui/Kbd.tsx";
import { type Sample, fetchSamples } from "../import/samples.ts";
import styles from "./CommandPalette.module.css";
import { COMMANDS, classItems, exampleItems } from "./paletteItems.ts";
import { type PaletteItem, type PaletteMatch, searchPalette } from "./search.ts";

interface CommandPaletteProps {
  readonly onClose: () => void;
  readonly onRun: (item: PaletteItem) => void;
}

function useSources(): readonly PaletteItem[] {
  const loadClasses = useBuildStore((s) => s.classes);
  const [samples, setSamples] = useState<readonly Sample[]>([]);
  const [classes, setClasses] = useState<readonly ClassInfo[]>([]);
  useEffect(() => {
    let live = true;
    fetchSamples().then(
      (loaded) => {
        if (live) setSamples(loaded);
      },
      () => undefined,
    );
    loadClasses().then(
      (loaded) => {
        if (live) setClasses(loaded);
      },
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [loadClasses]);
  return [...COMMANDS, ...exampleItems(samples), ...classItems(classes)];
}

function Label({ match }: { readonly match: PaletteMatch }) {
  const { label } = match.item;
  if (match.highlight === undefined) return <span className={styles.label}>{label}</span>;
  const { start, end } = match.highlight;
  return (
    <span className={styles.label}>
      {label.slice(0, start)}
      <span className={styles.matched}>{label.slice(start, end)}</span>
      {label.slice(end)}
    </span>
  );
}

export function CommandPalette({ onClose, onRun }: CommandPaletteProps) {
  const items = useSources();
  const [query, setQuery] = useState("");
  const [active, setActive] = useState(0);
  const input = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const listId = useId();
  const groups = searchPalette(items, query);
  const flat = groups.flatMap((group) => group.matches);
  const positions = new Map(flat.map((match, position) => [match, position]));
  const current = flat[Math.min(active, flat.length - 1)];
  const optionId = (item: PaletteItem) => `${listId}-${item.id}`;
  const activeId = current === undefined ? undefined : optionId(current.item);

  useEffect(() => {
    const previous = document.activeElement;
    input.current?.focus();
    return () => {
      if (previous instanceof HTMLElement && previous.isConnected) previous.focus();
    };
  }, []);

  useEffect(() => {
    const box = list.current;
    const option = activeId === undefined ? null : document.getElementById(activeId);
    if (box === null || option === null) return;
    if (option.offsetTop < box.scrollTop) box.scrollTop = option.offsetTop;
    const bottom = option.offsetTop + option.offsetHeight;
    if (bottom > box.scrollTop + box.clientHeight) box.scrollTop = bottom - box.clientHeight;
  }, [activeId]);

  const move = (step: number) => {
    if (flat.length === 0) return;
    const from = Math.min(active, flat.length - 1);
    setActive((from + step + flat.length) % flat.length);
  };

  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    switch (event.key) {
      case "ArrowDown":
        event.preventDefault();
        move(1);
        break;
      case "ArrowUp":
        event.preventDefault();
        move(-1);
        break;
      case "Enter":
        event.preventDefault();
        if (current !== undefined) onRun(current.item);
        break;
      case "Escape":
        event.preventDefault();
        onClose();
        break;
      case "Tab":
        event.preventDefault();
        break;
      default:
        break;
    }
  };

  return (
    <div className={styles.layer}>
      <div className={styles.scrim} aria-hidden="true" onClick={onClose} />
      <div
        role="dialog"
        aria-modal="true"
        aria-label="Command palette"
        className={cx(styles.dialog, glass.glassFloat)}
      >
        <div className={styles.search}>
          <Search size={20} strokeWidth={1.75} aria-hidden="true" />
          <input
            ref={input}
            role="combobox"
            aria-label="Search"
            aria-expanded={flat.length > 0}
            aria-controls={listId}
            aria-autocomplete="list"
            aria-activedescendant={activeId}
            className={styles.input}
            placeholder="Search classes, examples or commands"
            autoComplete="off"
            spellCheck={false}
            value={query}
            onChange={(event) => {
              setQuery(event.target.value);
              setActive(0);
            }}
            onKeyDown={onKeyDown}
          />
          <button
            type="button"
            tabIndex={-1}
            aria-label="Close"
            className={styles.close}
            onClick={onClose}
          >
            <Kbd>Esc</Kbd>
          </button>
        </div>
        {flat.length === 0 ? (
          <p className={styles.empty} role="status">
            No matches for “{query.trim()}”. Try a class, an example or a command.
          </p>
        ) : (
          <div
            ref={list}
            id={listId}
            role="listbox"
            aria-label="Results"
            className={styles.results}
          >
            {groups.map((group) => (
              <div key={group.name} role="group" aria-labelledby={`${listId}-${group.name}`}>
                <div id={`${listId}-${group.name}`} role="presentation" className={styles.heading}>
                  {group.name}
                </div>
                {group.matches.map((match) => {
                  const position = positions.get(match) ?? 0;
                  return (
                    <div
                      key={match.item.id}
                      id={optionId(match.item)}
                      role="option"
                      aria-selected={match === current}
                      className={styles.option}
                      onPointerMove={() => {
                        if (position !== active) setActive(position);
                      }}
                      onMouseDown={(event) => {
                        event.preventDefault();
                      }}
                      onClick={() => {
                        onRun(match.item);
                      }}
                    >
                      <Label match={match} />
                      {match.item.context !== undefined && (
                        <span className={styles.context}>{match.item.context}</span>
                      )}
                    </div>
                  );
                })}
              </div>
            ))}
          </div>
        )}
        <p className={cx(styles.footer, "caption")}>↑ ↓ to move · Enter to open · Esc to close</p>
      </div>
    </div>
  );
}
