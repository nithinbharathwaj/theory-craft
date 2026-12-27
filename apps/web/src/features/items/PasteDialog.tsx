import { useId, useState } from "react";

import type { ParsedItem } from "../../engine/contract.ts";
import { SLOT_NAMES, type SlotName, normaliseItemText } from "../../lib/build/items.ts";
import { Button } from "../../ui/Button.tsx";
import { cx } from "../../ui/cx.ts";
import { Dialog } from "../../ui/Dialog.tsx";
import { ItemCard, itemName } from "./ItemCard.tsx";
import { slotLabel } from "./itemArt.tsx";
import styles from "./Items.module.css";
import type { SlotContent } from "./SlotGrid.tsx";
import { validSlots } from "./slotRules.ts";
import { useItemReads } from "./useItemReads.ts";

export const NOT_AN_ITEM =
  "That doesn't look like an item. Copy it in game with Ctrl C while hovering the item.";

const NO_SLOT = "";

interface PasteDialogProps {
  readonly initialText: string;
  readonly slots: ReadonlyMap<SlotName, SlotContent>;
  readonly mainHand: (slot: SlotName) => ParsedItem | undefined;
  readonly defaultSlot: SlotName | undefined;
  readonly onAdd: (text: string, slot: SlotName | undefined) => Promise<boolean>;
  readonly onClose: () => void;
}

function isSlot(value: string): value is SlotName {
  return SLOT_NAMES.some((slot) => slot === value);
}

export function PasteDialog({
  initialText,
  slots,
  mainHand,
  defaultSlot,
  onAdd,
  onClose,
}: PasteDialogProps) {
  const [open, setOpen] = useState(true);
  const titleId = useId();
  const textId = useId();
  const slotId = useId();
  const problemId = useId();
  const [text, setText] = useState(initialText);
  const [chosen, setChosen] = useState<SlotName | undefined>(defaultSlot);
  const [adding, setAdding] = useState(false);
  const normalised = normaliseItemText(text);
  const reads = useItemReads(normalised === "" ? [] : [normalised]);
  const read = reads.kind === "ready" ? reads.reads.get(normalised) : undefined;
  const valid = read?.kind === "Item" ? validSlots(read, mainHand) : SLOT_NAMES;
  const slot = chosen !== undefined && valid.includes(chosen) ? chosen : undefined;
  const replaced = slot === undefined ? undefined : slots.get(slot)?.read;

  const problem =
    normalised !== "" && (read?.kind === "Unreadable" || reads.kind === "failed")
      ? NOT_AN_ITEM
      : undefined;

  return (
    <Dialog
      open={open}
      labelledBy={titleId}
      className={styles.pasteDialog}
      unsaved={normalised === "" ? undefined : "Discard the item text you pasted?"}
      onClose={onClose}
    >
      <h2 id={titleId} className={styles.dialogTitle}>
        Paste item
      </h2>
      <div className={styles.pasteColumns}>
        <div className={styles.pasteForm}>
          <label htmlFor={textId} className={styles.columnTitle}>
            Item text
          </label>
          <textarea
            id={textId}
            data-initial-focus
            value={text}
            rows={12}
            spellCheck={false}
            aria-describedby={problem === undefined ? undefined : problemId}
            aria-invalid={problem !== undefined || undefined}
            className={cx(styles.control, styles.itemText)}
            onChange={(event) => {
              setText(event.target.value);
            }}
          />
          {problem !== undefined && (
            <p id={problemId} role="alert" className={styles.problem}>
              {problem}
            </p>
          )}
          <label htmlFor={slotId} className={styles.field}>
            Equip in
            <select
              id={slotId}
              value={slot ?? NO_SLOT}
              className={styles.control}
              onChange={(event) => {
                const value = event.target.value;
                setChosen(isSlot(value) ? value : undefined);
              }}
            >
              <option value={NO_SLOT}>Don&apos;t equip</option>
              {valid.map((name) => (
                <option key={name} value={name}>
                  {slotLabel(name)}
                </option>
              ))}
            </select>
          </label>
          {slot !== undefined && (
            <p className="caption">
              {replaced?.kind === "Item" ? `Replaces ${itemName(replaced)}` : "Slot is empty"}
            </p>
          )}
        </div>
        <div className={styles.pastePreview} aria-live="polite">
          {normalised === "" ? (
            <p className="caption">Paste an item copied from the game or from trade.</p>
          ) : (
            read?.kind === "Item" && <ItemCard read={read} text={normalised} />
          )}
        </div>
      </div>
      <div className={styles.dialogFooter}>
        <Button
          variant="secondary"
          onClick={() => {
            setOpen(false);
          }}
        >
          Cancel
        </Button>
        <Button
          variant="primary"
          disabled={read?.kind !== "Item"}
          busy={adding}
          onClick={() => {
            setAdding(true);
            void onAdd(normalised, slot).then((added) => {
              setAdding(false);
              if (added) setOpen(false);
            });
          }}
        >
          Add item
        </Button>
      </div>
    </Dialog>
  );
}
