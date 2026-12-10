import { Check } from "lucide-react";

import { cx } from "../../ui/cx.ts";
import styles from "./ImportPage.module.css";

export const IMPORT_STEPS = ["Decoding", "Reading build", "Calculating"] as const;

export function ImportSteps({ done }: { readonly done: number }) {
  return (
    <ol className={styles.steps} aria-label="Import progress">
      {IMPORT_STEPS.map((step, index) => {
        const state = index < done ? "done" : index === done ? "current" : "pending";
        return (
          <li key={step} className={cx(styles.step, styles[state])}>
            <span className={styles.badge} aria-hidden="true">
              {state === "done" && <Check size={12} strokeWidth={2.5} />}
            </span>
            {step}
            <span className="visually-hidden">
              {state === "done" ? ", done" : state === "current" ? ", in progress" : ""}
            </span>
          </li>
        );
      })}
    </ol>
  );
}
