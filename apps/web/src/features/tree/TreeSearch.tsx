import { ChevronLeft, ChevronRight } from "lucide-react";
import { type KeyboardEvent, useEffect, useId, useMemo, useState } from "react";

import { Button } from "../../ui/Button.tsx";
import type { SearchIndex } from "./search.ts";
import styles from "./TreeSearch.module.css";
import type { TreeViewStore } from "./treeViewStore.ts";

interface TreeSearchProps {
  readonly search: SearchIndex;
  readonly store: TreeViewStore;
}

function countText(query: string, count: number): string {
  if (query.trim() === "") return "";
  if (count === 0) return "No matches";
  return count === 1 ? "1 match" : `${String(count)} matches`;
}

export function TreeSearch({ search, store }: TreeSearchProps) {
  const inputId = useId();
  const [query, setQuery] = useState("");
  const [current, setCurrent] = useState(-1);
  const matches = useMemo(() => search(query), [search, query]);
  useEffect(() => {
    store.getState().setMatches(matches.length === 0 ? null : new Set(matches));
  }, [store, matches]);

  const change = (next: string) => {
    setQuery(next);
    setCurrent(-1);
  };
  const go = (step: 1 | -1) => {
    const count = matches.length;
    if (count === 0) return;
    const next = current < 0 ? (step === 1 ? 0 : count - 1) : (current + step + count) % count;
    const node = matches[next];
    if (node === undefined) return;
    setCurrent(next);
    store.getState().focusOn(node);
  };
  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key === "Enter") {
      event.preventDefault();
      go(event.shiftKey ? -1 : 1);
    } else if (event.key === "Escape" && query !== "") {
      event.preventDefault();
      change("");
    }
  };
  const count = countText(query, matches.length);

  return (
    <div role="search" className={styles.search}>
      <label htmlFor={inputId} className="visually-hidden">
        Search nodes
      </label>
      <input
        id={inputId}
        type="search"
        className={styles.input}
        placeholder="Search nodes"
        value={query}
        data-empty={count === "No matches" || undefined}
        onChange={(event) => {
          change(event.target.value);
        }}
        onKeyDown={onKeyDown}
      />
      <span role="status" className={styles.count}>
        {count}
      </span>
      <Button
        variant="icon"
        size="sm"
        aria-label="Previous match"
        disabled={matches.length === 0}
        icon={<ChevronLeft size={16} aria-hidden="true" />}
        onClick={() => {
          go(-1);
        }}
      />
      <Button
        variant="icon"
        size="sm"
        aria-label="Next match"
        disabled={matches.length === 0}
        icon={<ChevronRight size={16} aria-hidden="true" />}
        onClick={() => {
          go(1);
        }}
      />
    </div>
  );
}
