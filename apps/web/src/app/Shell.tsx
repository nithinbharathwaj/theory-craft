import { type ReactNode, useEffect, useState } from "react";
import { Link, useMatch } from "react-router";

import { ExportButton } from "../features/library/ExportButton.tsx";
import { PaletteButton } from "../features/palette/PaletteButton.tsx";
import { SUPPORT_URL } from "../lib/supportUrl.ts";
import { cx } from "../ui/cx.ts";
import { ExternalLink } from "../ui/ExternalLink.tsx";
import { Backdrop } from "../ui/fx/Backdrop.tsx";
import { installBrowserPointerFx } from "../ui/fx/pointerFx.ts";
import glass from "../ui/glass.module.css";
import { ToastRegion } from "../ui/toast/ToastRegion.tsx";
import { RouteTabs } from "./RouteTabs.tsx";
import styles from "./Shell.module.css";
import { ShortcutsDialog } from "./ShortcutsDialog.tsx";
import { useGlobalShortcuts } from "./useGlobalShortcuts.ts";

interface ShellProps {
  readonly status?: ReactNode;
  readonly children: ReactNode;
}

export function Shell({ status, children }: ShellProps) {
  const onTree = useMatch("/b/:buildId/tree") !== null;
  const inFlow = useMatch("/new/*") !== null;
  const buildId = useMatch("/b/:buildId/*")?.params.buildId;
  const onBuild = buildId !== undefined;
  const [shortcutsOpen, setShortcutsOpen] = useState(false);
  const openShortcuts = () => {
    setShortcutsOpen(true);
  };
  useGlobalShortcuts({ buildId, inFlow }, openShortcuts);
  useEffect(installBrowserPointerFx, []);
  return (
    <div className={cx(styles.shell, inFlow && styles.flow)}>
      <Backdrop hidden={onTree} />
      <a className={styles.skipLink} href="#main">
        Skip to content
      </a>
      <header className={cx(styles.topbar, glass.glassChrome)}>
        <Link to="/" className={styles.brand}>
          <span className={styles.monogram} aria-hidden="true">
            tc
          </span>
          <span className={styles.wordmark}>theory-craft</span>
        </Link>
        {onBuild && <RouteTabs buildId={buildId} />}
        <PaletteButton onOpenShortcuts={openShortcuts} />
        {onBuild && <ExportButton />}
        {inFlow && (
          <Link to="/" className={styles.cancel}>
            Cancel
          </Link>
        )}
      </header>
      <main id="main" tabIndex={-1} className={styles.main}>
        {children}
      </main>
      <footer hidden={inFlow} className={cx(styles.statusbar, glass.glassChrome, "caption")}>
        <div className={styles.status}>{status}</div>
        <nav aria-label="Project" className={styles.links}>
          <button type="button" className={styles.linkButton} onClick={openShortcuts}>
            Keyboard shortcuts
          </button>
          <Link to="/about">About</Link>
          {SUPPORT_URL !== undefined && (
            <ExternalLink href={SUPPORT_URL}>Support the project</ExternalLink>
          )}
        </nav>
      </footer>
      <ShortcutsDialog
        open={shortcutsOpen}
        onClose={() => {
          setShortcutsOpen(false);
        }}
      />
      <ToastRegion />
    </div>
  );
}
