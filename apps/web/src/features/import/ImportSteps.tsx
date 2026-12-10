import { Check } from "lucide-react";

import { cx } from "../../ui/cx.ts";
import styles from "./ImportPage.module.css";

export const IMPORT_STEPS = ["Decoding", "Reading build", "Calculating"] as const;

export type ImportProgress = "loading-engine" | "working" | "done";

function Step({ label, done }: { readonly label: string; readonly done: boolean }) {
  return (
    <li className={cx(styles.step, done ? styles.done : styles.current)}>
      <span className={styles.badge} aria-hidden="true">
        {done && <Check size={12} strokeWidth={2.5} />}
      </span>
      {label}
      {done && <span className="visually-hidden">, done</span>}
    </li>
  );
}

export function ImportSteps({ progress }: { readonly progress: ImportProgress }) {
  const busy = progress !== "done";
  return (
    <ol className={styles.steps} aria-label="Import progress" aria-busy={busy}>
      {progress === "loading-engine" ? (
        <Step label="Loading engine" done={false} />
      ) : (
        IMPORT_STEPS.map((step) => <Step key={step} label={step} done={!busy} />)
      )}
    </ol>
  );
}
