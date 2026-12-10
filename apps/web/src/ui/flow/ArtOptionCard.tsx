import { Check, CircleDashed } from "lucide-react";
import { type CSSProperties, type ReactNode, useState } from "react";

import { useArtStore, useClassArt } from "../art/artStore.tsx";
import type { ArtSubject } from "../art/manifest.ts";
import { cx } from "../cx.ts";
import fx from "../fx/fx.module.css";
import styles from "./ArtOptionCard.module.css";

export type ArtOptionFace =
  | {
      readonly kind: "art";
      readonly subject: ArtSubject;
      readonly focus?: string;
      readonly detail?: ReactNode;
    }
  | { readonly kind: "later"; readonly caption: string };

interface ArtOptionCardProps {
  readonly name: string;
  readonly value: string;
  readonly checked: boolean;
  readonly title: string;
  readonly label: string;
  readonly face: ArtOptionFace;
  readonly index: number;
  readonly onSelect: (value: string) => void;
  readonly onConfirm?: (value: string) => void;
}

function CardArt({ subject }: { readonly subject: ArtSubject }) {
  const art = useClassArt();
  const saveData = useArtStore((state) => state.saveData);
  const failed = useArtStore((state) => state.failed);
  const markFailed = useArtStore((state) => state.markFailed);
  const [decoded, setDecoded] = useState(false);
  const source = saveData ? undefined : art?.artSource("card", subject);
  const shown = source !== undefined && !failed.has(source.src);
  return (
    <>
      <span className={cx(styles.monogram, shown && styles.covered)}>{subject.name.charAt(0)}</span>
      {shown && (
        <img
          className={cx(styles.art, fx.parallax, decoded && styles.decoded)}
          alt=""
          src={source.src}
          srcSet={source.srcSet}
          sizes="(max-width: 767px) 50vw, 228px"
          width={480}
          height={576}
          decoding="async"
          loading="lazy"
          onLoad={() => {
            setDecoded(true);
          }}
          onError={() => {
            markFailed(source.src);
          }}
        />
      )}
      <span className={fx.spotArt} />
    </>
  );
}

export function ArtOptionCard({
  name,
  value,
  checked,
  title,
  label,
  face,
  index,
  onSelect,
  onConfirm,
}: ArtOptionCardProps) {
  const enter: CSSProperties & Record<"--i", number> = { "--i": index };
  return (
    <label
      className={cx(
        styles.card,
        fx.lift,
        fx.hoverRing,
        face.kind === "later" && styles.later,
        checked && styles.selected,
      )}
      style={enter}
      data-fx="spot tilt parallax"
      onDoubleClick={() => {
        onSelect(value);
        onConfirm?.(value);
      }}
    >
      <input
        className="visually-hidden"
        type="radio"
        name={name}
        value={value}
        checked={checked}
        onChange={() => {
          onSelect(value);
        }}
      />
      <span className="visually-hidden">{label}</span>
      <span className={styles.frame} aria-hidden="true">
        {face.kind === "art" ? (
          <>
            <CardArt subject={face.subject} />
            <span className={styles.text}>
              <span className={styles.name}>{title}</span>
              {face.focus !== undefined && <span className={styles.focus}>{face.focus}</span>}
              {face.detail !== undefined && <span className={styles.detail}>{face.detail}</span>}
            </span>
          </>
        ) : (
          <span className={styles.laterBody}>
            <CircleDashed className={styles.laterIcon} size={32} strokeWidth={1.75} />
            <span className={styles.laterTitle}>{title}</span>
            <span className={styles.detail}>{face.caption}</span>
          </span>
        )}
        <span className={styles.indicator}>
          <span className={styles.dot}>
            <Check size={14} strokeWidth={2.5} />
          </span>
        </span>
      </span>
    </label>
  );
}
