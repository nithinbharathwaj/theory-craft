import { FileDown } from "lucide-react";
import { useId } from "react";
import { Link } from "react-router";

import type { ClassInfo } from "../../engine/contract.ts";
import type { SavedBuild } from "../../lib/library/savedBuild.ts";
import { ClassMedallion } from "../../ui/art/ClassMedallion.tsx";
import { cx } from "../../ui/cx.ts";
import fx from "../../ui/fx/fx.module.css";
import glass from "../../ui/glass.module.css";
import { Menu } from "../../ui/Menu.tsx";
import { describeAge } from "../build/age.ts";
import { artSubject } from "../build/IdentityTile.tsx";
import styles from "./BuildCard.module.css";

export type CardAction = "open" | "duplicate" | "export" | "delete";

const ACTIONS = [
  { id: "open", label: "Open" },
  { id: "duplicate", label: "Duplicate" },
  { id: "export", label: "Export code" },
  { id: "delete", label: "Delete…" },
] as const satisfies readonly { id: CardAction; label: string }[];

export function savedBuildName(build: SavedBuild): string {
  return build.name ?? "Imported build";
}

function isAction(id: string): id is CardAction {
  return ACTIONS.some((action) => action.id === id);
}

function describeCharacter(build: SavedBuild): string {
  if (build.origin === "import") {
    return build.from === "planner" ? "Imported from a planner file" : "Imported from a build code";
  }
  const { className, ascendancyName, level } = build.character;
  return [className, ascendancyName, `Level ${String(level)}`]
    .filter((part) => part !== null)
    .join(" · ");
}

interface BuildCardProps {
  readonly build: SavedBuild;
  readonly classes: readonly ClassInfo[];
  readonly now: number;
  readonly onAction: (action: CardAction, build: SavedBuild) => void;
  readonly linkRef: (link: HTMLAnchorElement | null) => void;
}

export function BuildCard({ build, classes, now, onAction, linkRef }: BuildCardProps) {
  const metaId = useId();
  const ageId = useId();
  const name = savedBuildName(build);
  return (
    <li className={cx(styles.card, glass.glass, glass.ring, fx.spot)} data-fx="spot">
      {build.origin === "new" ? (
        <ClassMedallion subject={artSubject(build.character, classes)} size="sm" />
      ) : (
        <span className={styles.tile} aria-hidden="true">
          <FileDown size={20} strokeWidth={1.75} />
        </span>
      )}
      <span className={styles.text}>
        <Link
          ref={linkRef}
          to={`/b/${build.id}`}
          className={styles.open}
          aria-describedby={`${metaId} ${ageId}`}
        >
          {name}
        </Link>
        <span className={styles.meta}>
          <span id={metaId}>{describeCharacter(build)}</span>
          <span id={ageId} title={new Date(build.updatedAt).toLocaleString()}>
            Edited {describeAge(build.updatedAt, now)}
          </span>
        </span>
      </span>
      <div className={styles.menu}>
        <Menu
          label="Actions"
          triggerLabel={`Actions for ${name}`}
          disabled={false}
          content={{ kind: "items", items: ACTIONS }}
          onOpen={() => undefined}
          onSelect={(id) => {
            if (isAction(id)) onAction(id, build);
          }}
        />
      </div>
    </li>
  );
}
