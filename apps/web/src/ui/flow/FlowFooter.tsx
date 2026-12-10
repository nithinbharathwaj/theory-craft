import { ArrowLeft, ArrowRight } from "lucide-react";

import type { ArtSubject } from "../art/manifest.ts";
import { ClassMedallion } from "../art/ClassMedallion.tsx";
import { Button } from "../Button.tsx";
import { cx } from "../cx.ts";
import glass from "../glass.module.css";
import styles from "./FlowFooter.module.css";

export interface FlowSummary {
  readonly subject?: ArtSubject;
  readonly title?: string;
  readonly caption: string;
}

interface FlowFooterProps {
  readonly formId: string;
  readonly primary: string;
  readonly summary: FlowSummary;
  readonly busy?: boolean;
  readonly onBack?: () => void;
}

export function FlowFooter({ formId, primary, summary, busy, onBack }: FlowFooterProps) {
  return (
    <div role="group" aria-label="Step actions" className={cx(styles.footer, glass.glassChrome)}>
      <div className={styles.inner}>
        <div className={styles.summary}>
          {summary.subject !== undefined && <ClassMedallion subject={summary.subject} size="sm" />}
          <div className={styles.text}>
            {summary.title !== undefined && <p className={styles.title}>{summary.title}</p>}
            <p className="caption">{summary.caption}</p>
          </div>
        </div>
        {onBack !== undefined && (
          <span className={styles.back}>
            <Button
              variant="ghost"
              size="lg"
              disabled={busy === true}
              icon={<ArrowLeft size={20} strokeWidth={1.75} aria-hidden="true" />}
              onClick={onBack}
            >
              <span className={styles.backText}>Back</span>
            </Button>
          </span>
        )}
        <span className={styles.primary}>
          <Button
            variant="primary"
            size="lg"
            type="submit"
            form={formId}
            busy={busy === true}
            trailingIcon={<ArrowRight size={16} strokeWidth={1.5} aria-hidden="true" />}
          >
            {primary}
          </Button>
        </span>
      </div>
    </div>
  );
}
