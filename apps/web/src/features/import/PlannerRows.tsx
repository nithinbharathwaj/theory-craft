import { Check, ChevronRight, Info, TriangleAlert } from "lucide-react";
import { useId, useState } from "react";

import { Button } from "../../ui/Button.tsx";
import { cx } from "../../ui/cx.ts";
import { Tag } from "../../ui/Tag.tsx";
import { NODE_KIND_LABELS, type ReviewRow, type RowDetail, type Tone } from "./plannerReview.ts";
import styles from "./PlannerReviewPage.module.css";

const SHOWN = 50;

const TONES = {
  warning: { Icon: TriangleAlert, word: "Warning:" },
  info: { Icon: Info, word: "Note:" },
  done: { Icon: Check, word: "Done:" },
} as const satisfies Record<Tone, unknown>;

const PLACEHOLDERS: ReadonlyMap<string, string> = new Map([
  ["nil", "An entry with no id"],
  ["table", "An entry whose id isn't text"],
]);

function DetailItems({ detail, all }: { readonly detail: RowDetail; readonly all: boolean }) {
  const end = all ? undefined : SHOWN;
  switch (detail.kind) {
    case "ids":
      return detail.items.slice(0, end).map(({ text, count }) => (
        <li key={text}>
          {PLACEHOLDERS.get(text) ?? <code className={styles.id}>{text}</code>}
          {count > 1 && ` ×${count.toLocaleString("en-US")}`}
        </li>
      ));
    case "nodes":
      return detail.items.slice(0, end).map((node) => {
        const kind = node.kind === null ? undefined : NODE_KIND_LABELS[node.kind];
        return (
          <li key={node.node_id} className={styles.node}>
            <span>{node.name ?? `Passive ${String(node.node_id)}`}</span>
            {kind !== undefined && <Tag tone="info">{kind}</Tag>}
            {node.string_id !== null && <code className={styles.muted}>{node.string_id}</code>}
            {node.noteKept && <span className={cx(styles.muted, "caption")}>Note kept</span>}
          </li>
        );
      });
    case "lines":
      return detail.items
        .slice(0, end)
        .map((line, at) => <li key={`${String(at)}-${line}`}>{line}</li>);
    default: {
      const unreachable: never = detail;
      throw new Error(`unknown detail ${JSON.stringify(unreachable)}`);
    }
  }
}

function Row({ row }: { readonly row: ReviewRow }) {
  const [open, setOpen] = useState(false);
  const [all, setAll] = useState(false);
  const rowId = useId();
  const listId = useId();
  const { Icon, word } = TONES[row.tone];
  const sentence = (
    <>
      <Icon className={styles[row.tone]} size={16} strokeWidth={1.5} aria-hidden="true" />
      <span className={styles.sentence}>
        <span className="visually-hidden">{word} </span>
        {row.text}
        {row.caption !== undefined && <span className="caption">{row.caption}</span>}
      </span>
    </>
  );
  if (row.detail === undefined) {
    return <li className={cx(styles.row, styles.plain)}>{sentence}</li>;
  }
  const total = row.detail.items.length;
  return (
    <li>
      <button
        type="button"
        id={rowId}
        className={styles.row}
        aria-expanded={open}
        aria-controls={listId}
        onClick={() => {
          setOpen(!open);
        }}
      >
        <ChevronRight className={styles.chevron} size={16} strokeWidth={1.5} aria-hidden="true" />
        {sentence}
        <span className={styles.toggle}>
          {open ? "Hide" : `Show ${total.toLocaleString("en-US")}`}
        </span>
      </button>
      <div id={listId} hidden={!open} className={styles.detail}>
        <ul aria-labelledby={rowId}>
          <DetailItems detail={row.detail} all={all} />
        </ul>
        {total > SHOWN && (
          <Button
            variant="ghost"
            size="sm"
            onClick={() => {
              setAll(!all);
            }}
          >
            {all ? "Hide" : `Show all ${total.toLocaleString("en-US")}`}
          </Button>
        )}
      </div>
    </li>
  );
}

export function PlannerRows({
  label,
  rows,
}: {
  readonly label: string;
  readonly rows: readonly ReviewRow[];
}) {
  const labelId = useId();
  if (rows.length === 0) return null;
  return (
    <section aria-labelledby={labelId}>
      <h2 id={labelId} className={styles.section}>
        {label}
      </h2>
      <ul className={styles.rows}>
        {rows.map((row) => (
          <Row key={row.id} row={row} />
        ))}
      </ul>
    </section>
  );
}
