import { DeltaChip } from "../../ui/DeltaChip.tsx";
import { Skeleton } from "../../ui/Skeleton.tsx";
import { type RowDelta, largestFirst } from "../stats/statDeltas.ts";
import { KIND_LABELS } from "./AllocatedNodeList.tsx";
import type { Point, TreeNode } from "./render/model.ts";
import styles from "./NodeTooltip.module.css";

export type HoverPreview =
  | { readonly status: "pending" }
  | { readonly status: "path"; readonly nodes: readonly number[] }
  | { readonly status: "unreachable" }
  | { readonly status: "removal"; readonly nodes: readonly number[] }
  | { readonly status: "failed"; readonly message: string };

export type DiffPreview =
  | { readonly status: "pending" }
  | { readonly status: "ready"; readonly rows: readonly RowDelta[] }
  | { readonly status: "failed" };

interface NodeTooltipProps {
  readonly node: TreeNode;
  readonly at: Point;
  readonly allocated: boolean;
  readonly weaponSet: number | undefined;
  readonly preview: HoverPreview;
  readonly diff?: DiffPreview | undefined;
}

const OFFSET_PX = 16;
const SHOWN_DELTAS = 5;
const SKELETON_DELTAS = 3;

function points(count: number): string {
  return `${String(count)} ${count === 1 ? "point" : "points"}`;
}

function previewLine(preview: HoverPreview): string {
  switch (preview.status) {
    case "pending":
      return "Finding the path…";
    case "path":
      return `Takes ${points(preview.nodes.length)}`;
    case "unreachable":
      return "No path from your allocated passives";
    case "removal":
      return `Frees ${points(preview.nodes.length)}`;
    case "failed":
      return preview.message;
  }
}

function hint(preview: HoverPreview): string | undefined {
  switch (preview.status) {
    case "path":
      return "Click to allocate";
    case "removal":
      return "Click to remove";
    case "pending":
    case "unreachable":
    case "failed":
      return undefined;
  }
}

function Deltas({ diff, allocated }: { readonly diff: DiffPreview; readonly allocated: boolean }) {
  if (diff.status === "pending") {
    return (
      <div className={styles.deltas} aria-label="Calculating the change">
        {Array.from({ length: SKELETON_DELTAS }, (_, row) => (
          <Skeleton key={row} shape="line" width="100%" />
        ))}
      </div>
    );
  }
  if (diff.status === "failed") return <p className={styles.line}>Couldn't preview this change</p>;
  if (diff.rows.length === 0) {
    return (
      <p className={styles.line}>
        {allocated
          ? "No changes from removing this passive"
          : "No changes from allocating this passive"}
      </p>
    );
  }
  const rows = largestFirst(diff.rows).slice(0, SHOWN_DELTAS);
  const more = diff.rows.length - rows.length;
  return (
    <div className={styles.deltas}>
      <ul>
        {rows.map((row) => (
          <li key={row.def.label + row.def.stat} className={styles.delta}>
            <span>{row.def.label}</span>
            <DeltaChip label={row.def.label} {...row} />
          </li>
        ))}
      </ul>
      {more > 0 && <p className={styles.hint}>+{more} more in the sidebar</p>}
    </div>
  );
}

export function NodeTooltip({ node, at, allocated, weaponSet, preview, diff }: NodeTooltipProps) {
  const tip = hint(preview);
  return (
    <div
      role="tooltip"
      className={styles.tooltip}
      style={{ left: at.x + OFFSET_PX, top: at.y + OFFSET_PX }}
    >
      <p className={styles.kind}>{KIND_LABELS[node.kind]}</p>
      <p className={styles.name}>{node.name}</p>
      {allocated && (
        <p className={styles.line}>
          {weaponSet === undefined ? "Allocated" : `Allocated in weapon set ${String(weaponSet)}`}
        </p>
      )}
      <p className={styles.line}>{previewLine(preview)}</p>
      {diff !== undefined && (preview.status === "path" || preview.status === "removal") && (
        <Deltas diff={diff} allocated={allocated} />
      )}
      {tip !== undefined && <p className={styles.hint}>{tip}</p>}
    </div>
  );
}
