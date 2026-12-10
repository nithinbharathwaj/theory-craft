import { Check } from "lucide-react";
import { Fragment } from "react";
import { Link } from "react-router";

import { cx } from "../cx.ts";
import styles from "./Stepper.module.css";

export interface Step {
  readonly label: string;
  readonly to: string;
  readonly optional?: boolean;
}

interface StepperProps {
  readonly steps: readonly Step[];
  readonly current: number;
}

type StepState = "completed" | "current" | "upcoming";

const SPOKEN: Record<StepState, string> = {
  completed: "completed",
  current: "current",
  upcoming: "not started",
};

function stateOf(index: number, current: number): StepState {
  if (index < current) return "completed";
  return index === current ? "current" : "upcoming";
}

export function Stepper({ steps, current }: StepperProps) {
  return (
    <ol aria-label="Steps" className={styles.stepper}>
      {steps.map((step, index) => {
        const state = stateOf(index, current);
        const body = (
          <>
            <span className={styles.marker} aria-hidden="true">
              {state === "completed" ? <Check size={16} strokeWidth={2.5} /> : String(index + 1)}
            </span>
            <span className={styles.label} aria-hidden="true">
              {step.label}
              {step.optional === true && <span className={styles.optional}> optional</span>}
            </span>
            <span className="visually-hidden">
              {`Step ${String(index + 1)} of ${String(steps.length)}, ${step.label}, ${SPOKEN[state]}`}
            </span>
          </>
        );
        return (
          <Fragment key={step.label}>
            {index > 0 && (
              <li
                role="none"
                aria-hidden="true"
                className={cx(styles.connector, index <= current && styles.filled)}
              />
            )}
            <li
              className={cx(styles.step, styles[state])}
              aria-current={state === "current" ? "step" : undefined}
            >
              {state === "completed" ? (
                <Link to={step.to} className={styles.item}>
                  {body}
                </Link>
              ) : (
                <span className={styles.item}>{body}</span>
              )}
            </li>
          </Fragment>
        );
      })}
    </ol>
  );
}
