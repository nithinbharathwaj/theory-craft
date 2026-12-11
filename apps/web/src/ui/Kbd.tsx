import type { ReactNode } from "react";

import styles from "./Kbd.module.css";

/** Report whether the browser runs on macOS or iOS, by user agent. */
export function isApplePlatform(): boolean {
  return /Mac|iPhone|iPad/.test(navigator.userAgent);
}

export function Kbd({ children }: { readonly children: ReactNode }) {
  return <kbd className={styles.kbd}>{children}</kbd>;
}
