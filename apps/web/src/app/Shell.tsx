import type { ReactNode } from "react";
import { Link } from "react-router";

import { SUPPORT_URL } from "../lib/supportUrl.ts";
import { cx } from "../ui/cx.ts";
import { ExternalLink } from "../ui/ExternalLink.tsx";
import styles from "./Shell.module.css";

interface ShellProps {
  readonly status?: ReactNode;
  readonly children: ReactNode;
}

export function Shell({ status, children }: ShellProps) {
  return (
    <div className={styles.shell}>
      <a className={styles.skipLink} href="#main">
        Skip to content
      </a>
      <header className={styles.topbar}>
        <Link to="/" className={styles.wordmark}>
          theory-craft
        </Link>
      </header>
      <main id="main" tabIndex={-1} className={styles.main}>
        {children}
      </main>
      <footer className={cx(styles.statusbar, "caption")}>
        <div className={styles.status}>{status}</div>
        <nav aria-label="Project" className={styles.links}>
          <Link to="/about">About</Link>
          {SUPPORT_URL !== undefined && (
            <ExternalLink href={SUPPORT_URL}>Support the project</ExternalLink>
          )}
        </nav>
      </footer>
    </div>
  );
}
