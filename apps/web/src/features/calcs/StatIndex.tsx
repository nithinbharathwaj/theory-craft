import { useState } from "react";
import { Link } from "react-router";

import type { NumericOutputKey, Output } from "../../engine/contract.ts";
import { cx } from "../../ui/cx.ts";
import { STAT_GROUPS } from "../stats/displayStats.ts";
import { NOT_CALCULATED } from "../stats/statValues.ts";
import styles from "./Calcs.module.css";
import { indexGroups, rowText } from "./calcsStats.ts";

interface StatIndexProps {
  readonly output: Output;
  readonly selected: NumericOutputKey;
}

export function StatIndex({ output, selected }: StatIndexProps) {
  const [query, setQuery] = useState("");
  const needle = query.trim().toLowerCase();
  const groups = indexGroups(STAT_GROUPS, output)
    .map((group) => ({
      ...group,
      rows: group.rows.filter((row) => row.label.toLowerCase().includes(needle)),
    }))
    .filter((group) => group.rows.length > 0);
  return (
    <nav aria-label="Stats" className={styles.index}>
      <input
        type="search"
        className={styles.search}
        aria-label="Find a stat"
        placeholder="Find a stat"
        value={query}
        onChange={(event) => {
          setQuery(event.target.value);
        }}
      />
      {groups.map((group) => (
        <div key={group.id}>
          <h2 className={cx("overline", styles.indexTitle)}>{group.title}</h2>
          <ul className={styles.indexList}>
            {group.rows.map((row) => (
              <li key={row.stat}>
                <Link
                  to={{ search: `?stat=${row.stat}` }}
                  replace
                  aria-current={row.stat === selected ? "page" : undefined}
                  className={styles.indexLink}
                >
                  <span>{row.label}</span>
                  <span className={styles.indexValue}>
                    {rowText(row, output) ?? NOT_CALCULATED}
                  </span>
                </Link>
              </li>
            ))}
          </ul>
        </div>
      ))}
    </nav>
  );
}
