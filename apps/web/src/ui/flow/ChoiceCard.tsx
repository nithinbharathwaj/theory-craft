import { ArrowRight } from "lucide-react";
import type { ReactNode } from "react";
import { Link } from "react-router";

import buttonStyles from "../Button.module.css";
import { cx } from "../cx.ts";
import fx from "../fx/fx.module.css";
import glass from "../glass.module.css";
import styles from "./ChoiceCard.module.css";

interface ChoiceCardProps {
  readonly to: string;
  readonly title: string;
  readonly body: string;
  readonly top: ReactNode;
  readonly meta: ReactNode;
  readonly action: string;
  readonly primary?: boolean;
  readonly onIntent?: () => void;
}

export function ChoiceCard({
  to,
  title,
  body,
  top,
  meta,
  action,
  primary,
  onIntent,
}: ChoiceCardProps) {
  return (
    <Link
      to={to}
      className={cx(styles.card, glass.glass, glass.ring, fx.spot, fx.liftChoice)}
      data-fx="spot tilt"
      onPointerEnter={onIntent}
      onFocus={onIntent}
    >
      <span className={styles.top}>{top}</span>
      <h2 className={styles.title}>{title}</h2>
      <p className={styles.body}>{body}</p>
      <span className={styles.footer}>
        <span className={styles.meta}>{meta}</span>
        <span
          aria-hidden="true"
          className={cx(
            buttonStyles.button,
            buttonStyles.lg,
            primary === true ? buttonStyles.primary : buttonStyles.secondary,
            styles.action,
          )}
        >
          {action}
          <span className={buttonStyles.trailing}>
            <ArrowRight size={16} strokeWidth={1.5} />
          </span>
        </span>
      </span>
    </Link>
  );
}
