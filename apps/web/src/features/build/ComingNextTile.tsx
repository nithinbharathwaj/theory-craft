import { Gem, Network, Shield } from "lucide-react";
import { useId, useState } from "react";

import { BentoTile } from "../../ui/bento/BentoTile.tsx";
import { LIMITED_SUPPORT_TEXT } from "../import/LimitedSupportNotice.tsx";
import styles from "./BuildOverview.module.css";

const COMING = [
  { name: "Passive tree", Icon: Network },
  { name: "Skills", Icon: Gem },
  { name: "Items", Icon: Shield },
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
        {COMING.map(({ name, Icon }) => (
          <li key={name} className={styles.comingItem}>
            <Icon size={24} strokeWidth={1.5} aria-hidden="true" />
            <span>
              <strong className={styles.comingName}>{name}</strong>
              <span className="caption">Coming in a later version</span>
            </span>
          </li>
        ))}
      </ul>
      <p id={noteId} hidden={!open} className={styles.supported}>
        {LIMITED_SUPPORT_TEXT}
      </p>
    </BentoTile>
  );
}
