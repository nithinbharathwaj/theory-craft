import { CircleAlert, Info, TriangleAlert } from "lucide-react";
import type { ReactNode } from "react";

import styles from "./Banner.module.css";
import { cx } from "./cx.ts";

type Tone = "info" | "warning" | "error";

const ICONS = { info: Info, warning: TriangleAlert, error: CircleAlert } as const;

interface BannerProps {
  readonly tone: Tone;
  readonly title: string;
  readonly children?: ReactNode;
  readonly actions?: ReactNode;
  readonly alert?: boolean;
}

export function Banner({ tone, title, children, actions, alert = false }: BannerProps) {
  const Icon = ICONS[tone];
  return (
    <div role={alert ? "alert" : "status"} className={cx(styles.banner, styles[tone])}>
      <Icon className={styles.icon} size={20} strokeWidth={1.5} aria-hidden="true" />
      <div className={styles.content}>
        <p className={styles.title}>{title}</p>
        {children !== undefined && <div className={styles.body}>{children}</div>}
        {actions !== undefined && <div className={styles.actions}>{actions}</div>}
      </div>
    </div>
  );
}
