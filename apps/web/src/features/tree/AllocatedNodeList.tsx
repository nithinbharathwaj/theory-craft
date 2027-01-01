import { useId } from "react";

import type { NodeKind, TreeModel } from "./render/model.ts";
import styles from "./TreePage.module.css";

const KIND_LABELS: Readonly<Record<NodeKind, string>> = {
  classStart: "Class start",
  ascendancyStart: "Ascendancy start",
  keystone: "Keystone",
  notable: "Notable passive",
  ascendancyNotable: "Ascendancy notable",
  attribute: "Attribute passive",
  small: "Passive",
  ascendancySmall: "Ascendancy passive",
  jewelSocket: "Jewel socket",
  questReward: "Quest reward",
  centreArt: "Group art",
};

const KIND_ORDER = Object.keys(KIND_LABELS).filter((kind): kind is NodeKind => kind in KIND_LABELS);

interface AllocatedNodeListProps {
  readonly model: TreeModel;
  readonly allocated: ReadonlySet<number>;
}

/** Names of the `allocated` nodes of `model`, grouped by kind: the text stand-in for the canvas. */
export function AllocatedNodeList({ model, allocated }: AllocatedNodeListProps) {
  const headingId = useId();
  const nodes = model.nodes.filter((node) => allocated.has(node.id));
  return (
    <section aria-labelledby={headingId} className={styles.nodeList}>
      <h2 id={headingId}>Allocated passives</h2>
      {nodes.length === 0 ? (
        <p>No passives allocated.</p>
      ) : (
        KIND_ORDER.map((kind) => {
          const ofKind = nodes.filter((node) => node.kind === kind);
          if (ofKind.length === 0) return null;
          return (
            <section key={kind} aria-label={KIND_LABELS[kind]}>
              <h3>{KIND_LABELS[kind]}</h3>
              <ul>
                {ofKind.map((node) => (
                  <li key={node.id}>{node.name}</li>
                ))}
              </ul>
            </section>
          );
        })
      )}
    </section>
  );
}
