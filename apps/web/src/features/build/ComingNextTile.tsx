import { Gem, Network, Shield } from "lucide-react";
import { useId, useState } from "react";
import { Link } from "react-router";

import { BentoTile } from "../../ui/bento/BentoTile.tsx";
import { cx } from "../../ui/cx.ts";
import { LIMITED_SUPPORT_TEXT } from "../import/LimitedSupportNotice.tsx";
import styles from "./BuildOverview.module.css";

const COMING = [
  { name: "Passive tree", Icon: Network, to: "tree", caption: "View the allocated passives" },
  { name: "Skills", Icon: Gem, to: undefined, caption: "Coming in a later version" },
  { name: "Items", Icon: Shield, to: undefined, caption: "Coming in a later version" },
] as const;

export function ComingNextTile() {
  const [open, setOpen] = useState(false);
  const noteId = useId();
  return (
    <BentoTile
      span="full"
      title="Coming next"
      aside={
        <button
          type="button"
          className={styles.textLink}
          aria-expanded={open}
          aria-controls={noteId}
          onClick={() => {
            setOpen(!open);
          }}
        >
          What&rsquo;s supported
        </button>
      }
    >
      <ul className={styles.coming}>
        {COMING.map(({ name, Icon, to, caption }) => {
          const body = (
            <>
              <Icon size={24} strokeWidth={1.5} aria-hidden="true" />
              <span>
                <strong className={styles.comingName}>{name}</strong>
                <span className="caption">{caption}</span>
              </span>
            </>
          );
          return (
            <li key={name} className={styles.comingSlot}>
              {to === undefined ? (
                <span className={styles.comingItem}>{body}</span>
              ) : (
                <Link to={to} className={cx(styles.comingItem, styles.comingLink)}>
                  {body}
                </Link>
              )}
            </li>
          );
        })}
      </ul>
      <p id={noteId} hidden={!open} className={styles.supported}>
        {LIMITED_SUPPORT_TEXT}
      </p>
    </BentoTile>
  );
}
