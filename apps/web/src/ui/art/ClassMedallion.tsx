import { cx } from "../cx.ts";
import { useArtStore, useClassArt } from "./artStore.tsx";
import styles from "./ClassMedallion.module.css";
import type { ArtSubject } from "./manifest.ts";

export const MEDALLION_PX = { xs: 32, sm: 40, stack: 56, md: 64, lg: 96 } as const;

export type MedallionSize = keyof typeof MEDALLION_PX;

interface ClassMedallionProps {
  readonly subject: ArtSubject;
  readonly size: MedallionSize;
  readonly className?: string;
  readonly onSettled?: (loaded: boolean) => void;
}

export function ClassMedallion({ subject, size, className, onSettled }: ClassMedallionProps) {
  const art = useClassArt();
  const failed = useArtStore((state) => state.failed);
  const markFailed = useArtStore((state) => state.markFailed);
  const source = art?.artSource("medallion", subject);
  const px = MEDALLION_PX[size];
  return (
    <span className={cx(styles.medallion, styles[size], className)} aria-hidden="true">
      <span className={styles.monogram}>{subject.name.charAt(0)}</span>
      {source !== undefined && !failed.has(source.src) && (
        <img
          className={styles.image}
          alt=""
          src={source.src}
          srcSet={source.srcSet}
          sizes={`${String(px)}px`}
          width={px}
          height={px}
          decoding="async"
          onLoad={() => onSettled?.(true)}
          onError={() => {
            markFailed(source.src);
            onSettled?.(false);
          }}
        />
      )}
    </span>
  );
}
