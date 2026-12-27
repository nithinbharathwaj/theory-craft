import { type ReactNode, useEffect, useRef, useState } from "react";

import { Button } from "./Button.tsx";
import styles from "./ConfirmDialog.module.css";
import { cx } from "./cx.ts";
import glass from "./glass.module.css";

interface DialogProps {
  readonly open: boolean;
  readonly labelledBy: string;
  readonly describedBy?: string;
  readonly className?: string | undefined;
  readonly unsaved?: string | undefined;
  readonly onClose: () => void;
  readonly children: ReactNode;
}

export function Dialog({
  open,
  labelledBy,
  describedBy,
  className,
  unsaved,
  onClose,
  children,
}: DialogProps) {
  const dialog = useRef<HTMLDialogElement>(null);
  const prompt = useRef<HTMLDivElement>(null);
  const [asking, setAsking] = useState(false);

  useEffect(() => {
    const element = dialog.current;
    if (element === null) return;
    if (open && !element.open) {
      element.showModal();
      element.querySelector<HTMLElement>("[data-initial-focus]")?.focus();
    }
    if (!open && element.open) element.close();
  }, [open]);

  useEffect(() => {
    if (asking) prompt.current?.querySelector("button")?.focus();
  }, [asking]);

  const dismiss = () => {
    if (unsaved !== undefined && !asking) setAsking(true);
    else dialog.current?.close();
  };

  return (
    <dialog
      ref={dialog}
      aria-labelledby={labelledBy}
      aria-describedby={describedBy}
      className={cx(className ?? styles.dialog, glass.glassFloat)}
      onCancel={(event) => {
        event.preventDefault();
        dismiss();
      }}
      onKeyDown={(event) => {
        if (event.key !== "Escape") return;
        event.preventDefault();
        event.stopPropagation();
        if (asking) setAsking(false);
        else dismiss();
      }}
      onClose={() => {
        setAsking(false);
        onClose();
      }}
    >
      {children}
      {asking && unsaved !== undefined && (
        <div ref={prompt} role="alert" className={styles.discard}>
          <p className={styles.body}>{unsaved}</p>
          <div className={styles.footer}>
            <Button
              variant="secondary"
              onClick={() => {
                setAsking(false);
              }}
            >
              Keep editing
            </Button>
            <Button
              variant="danger"
              onClick={() => {
                dialog.current?.close();
              }}
            >
              Discard
            </Button>
          </div>
        </div>
      )}
    </dialog>
  );
}
