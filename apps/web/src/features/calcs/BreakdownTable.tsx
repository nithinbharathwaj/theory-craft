import { useState } from "react";

import { cx } from "../../ui/cx.ts";
import { Tag } from "../../ui/Tag.tsx";
import styles from "./Calcs.module.css";
import type { BreakdownSection } from "./breakdown.ts";

const TOP_ROWS = 12;

export function BreakdownTable({ section }: { readonly section: BreakdownSection }) {
  const [all, setAll] = useState(false);
  const rows = all ? section.rows : section.rows.slice(0, TOP_ROWS);
  return (
    <div className={styles.section}>
      <table className={styles.table}>
        <caption className={cx("overline", styles.caption)}>
          <span>
            {section.title}
            <span className="visually-hidden">, total</span>
          </span>{" "}
          <span className={styles.total}>{section.total}</span>
        </caption>
        <thead className="visually-hidden">
          <tr>
            <th scope="col">Value</th>
            <th scope="col">Source</th>
            <th scope="col">Tags</th>
            <th scope="col" className={styles.shareCell}>
              Share
            </th>
          </tr>
        </thead>
        <tbody>
          {rows.map((row) => (
            <tr key={row.key}>
              <td className={styles.valueCell}>{row.value}</td>
              <td className={styles.sourceCell}>
                {row.name} <span className="caption">· {row.kind}</span>
              </td>
              <td className={styles.tagsCell}>
                {row.tags.map((tag, index) => (
                  <Tag key={`${String(index)}-${tag}`} tone="info">
                    {tag}
                  </Tag>
                ))}
              </td>
              <td className={styles.shareCell}>
                <span className={styles.bar} aria-hidden="true">
                  <span className={styles.fill} style={{ width: `${String(row.share * 100)}%` }} />
                </span>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      {!all && section.rows.length > TOP_ROWS && (
        <button
          type="button"
          className={styles.showAll}
          onClick={() => {
            setAll(true);
          }}
        >
          Show all {section.rows.length}
        </button>
      )}
    </div>
  );
}
