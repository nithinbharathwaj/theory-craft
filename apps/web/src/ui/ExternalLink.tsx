import { ExternalLink as ExternalIcon } from "lucide-react";
import type { ReactNode } from "react";

import { cx } from "./cx.ts";
import styles from "./ExternalLink.module.css";

interface ExternalLinkProps {
  readonly href: string;
  readonly children: ReactNode;
  readonly className?: string | undefined;
}

export function ExternalLink({ href, children, className }: ExternalLinkProps) {
  return (
    <a href={href} target="_blank" rel="noopener noreferrer" className={cx(styles.link, className)}>
      {children}
      <ExternalIcon className={styles.icon} size={12} strokeWidth={1.5} aria-hidden="true" />
      <span className="visually-hidden"> (opens in a new tab)</span>
    </a>
  );
}
