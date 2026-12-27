import { KIND_LABELS } from "./AllocatedNodeList.tsx";
import type { Point, TreeNode } from "./render/model.ts";
import styles from "./NodeTooltip.module.css";

export type HoverPreview =
  | { readonly status: "pending" }
  | { readonly status: "path"; readonly nodes: readonly number[] }
  | { readonly status: "unreachable" }
  | { readonly status: "removal"; readonly nodes: readonly number[] }
  | { readonly status: "failed"; readonly message: string };

interface NodeTooltipProps {
  readonly node: TreeNode;
  readonly at: Point;
  readonly allocated: boolean;
  readonly weaponSet: number | undefined;
  readonly preview: HoverPreview;
}

const OFFSET_PX = 16;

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

export function NodeTooltip({ node, at, allocated, weaponSet, preview }: NodeTooltipProps) {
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
      {tip !== undefined && <p className={styles.hint}>{tip}</p>}
    </div>
  );
}
