import { type ReactNode, useId } from "react";

import { cx } from "../cx.ts";
import fx from "../fx/fx.module.css";
import glass from "../glass.module.css";
import { Skeleton } from "../Skeleton.tsx";
import styles from "./Bento.module.css";

export type BentoSpan = "hero" | "half" | "quarter" | "full";

type Heading =
  { readonly title: string; readonly aside?: ReactNode } | { readonly labelledBy: string };

type BentoTileProps = Heading & {
  readonly span: BentoSpan;
  readonly id?: string;
  readonly spot?: boolean;
  readonly loading?: boolean;
  readonly className?: string;
  readonly fxAttributes?: string;
  readonly children: ReactNode;
};

export function BentoGrid({ children }: { readonly children: ReactNode }) {
  return <div className={styles.grid}>{children}</div>;
}

export function BentoTile(props: BentoTileProps) {
  const { span, id, spot = false, loading = false, className, fxAttributes, children } = props;
  const titleId = useId();
  const labelledBy = "labelledBy" in props ? props.labelledBy : titleId;
  return (
    <section
      id={id}
      aria-labelledby={labelledBy}
      aria-busy={loading || undefined}
      className={cx(styles.tile, styles[span], glass.glass, glass.ring, spot && fx.spot, className)}
      data-fx={fxAttributes ?? (spot ? "spot" : undefined)}
    >
      {"title" in props && (
        <header className={styles.header}>
          <h2 id={titleId} className={styles.title}>
            {props.title}
          </h2>
          {!loading && props.aside}
        </header>
      )}
      {loading ? (
        <div className={styles.loading}>
          <span className="visually-hidden">Loading</span>
          <Skeleton shape="line" width="40%" />
          <Skeleton shape="block" height="100%" />
        </div>
      ) : (
        children
      )}
    </section>
  );
}
