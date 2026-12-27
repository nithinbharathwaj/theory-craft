import { useId } from "react";

import { usePreferencesStore } from "../stores/preferencesContext.tsx";
import { Button } from "../ui/Button.tsx";
import dialogStyles from "../ui/ConfirmDialog.module.css";
import { cx } from "../ui/cx.ts";
import { Dialog } from "../ui/Dialog.tsx";
import { Kbd, isApplePlatform } from "../ui/Kbd.tsx";
import { BUILD_SECTIONS } from "./buildSections.ts";
import styles from "./ShortcutsDialog.module.css";

interface Shortcut {
  readonly keys: readonly string[];
  readonly action: string;
}

function shortcuts(): readonly Shortcut[] {
  return [
    { keys: [isApplePlatform() ? "⌘ K" : "Ctrl K"], action: "Open the command palette" },
    { keys: ["/"], action: "Open the command palette" },
    ...BUILD_SECTIONS.map((section) => ({
      keys: ["G", section.key.toUpperCase()],
      action: `Go to ${section.label}`,
    })),
    { keys: ["G", "H"], action: "Go to Start" },
    { keys: ["G", "A"], action: "Go to About" },
    { keys: ["N"], action: "New build" },
    { keys: ["I"], action: "Import" },
    { keys: ["?"], action: "Keyboard shortcuts" },
    { keys: ["Esc"], action: "Close the topmost overlay" },
  ];
}

interface ShortcutsDialogProps {
  readonly open: boolean;
  readonly onClose: () => void;
}

export function ShortcutsDialog({ open, onClose }: ShortcutsDialogProps) {
  const titleId = useId();
  const enabled = usePreferencesStore((s) => s.singleKeyShortcuts !== false);
  const setPreference = usePreferencesStore((s) => s.setPreference);

  return (
    <Dialog open={open} labelledBy={titleId} onClose={onClose}>
      <h2 id={titleId} className={dialogStyles.title}>
        Keyboard shortcuts
      </h2>
      <table className={styles.table}>
        <tbody>
          {shortcuts().map(({ keys, action }) => (
            <tr key={keys.join(" ")}>
              <td className={styles.keys}>
                {keys.map((key, i) => (
                  <span key={key}>
                    {i > 0 && <span className={styles.then}> then </span>}
                    <Kbd>{key}</Kbd>
                  </span>
                ))}
              </td>
              <td>{action}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <label className={styles.toggle}>
        <input
          type="checkbox"
          checked={enabled}
          onChange={(event) => {
            setPreference("singleKeyShortcuts", event.target.checked);
          }}
        />
        Single-key shortcuts
      </label>
      <p className={cx(styles.note, "caption")}>
        Turn these off if they get in the way of a screen reader or voice control. The palette
        shortcut, Esc, and Keyboard shortcuts in the status bar or the palette always work.
      </p>
      <div className={dialogStyles.footer}>
        <Button variant="secondary" onClick={onClose}>
          Close
        </Button>
      </div>
    </Dialog>
  );
}
