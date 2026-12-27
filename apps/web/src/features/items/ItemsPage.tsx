import { ClipboardPaste, Plus } from "lucide-react";
import { type RefObject, useEffect, useId, useMemo, useRef, useState } from "react";
import { Navigate, useParams } from "react-router";

import type { ParsedItem } from "../../engine/contract.ts";
import { mechanicMessage } from "../../engine/mechanics.ts";
import {
  type BuildItems,
  type ItemEdit,
  SLOT_NAMES,
  type SlotName,
  readItems,
} from "../../lib/build/items.ts";
import { BuildXmlError } from "../../lib/library/characterXml.ts";
import type { BuildCodeProblem } from "../../lib/library/exportCode.ts";
import { type LoadedBuild, useBuildStore } from "../../stores/build.tsx";
import { Banner } from "../../ui/Banner.tsx";
import { Button } from "../../ui/Button.tsx";
import { cx } from "../../ui/cx.ts";
import glass from "../../ui/glass.module.css";
import { PageTitle } from "../../ui/PageTitle.tsx";
import { Skeleton } from "../../ui/Skeleton.tsx";
import { OpeningBuild } from "../build/BuildPage.tsx";
import layout from "../build/BuildPage.module.css";
import { isTextField } from "../start/pastedBuild.ts";
import { StatsSidebar } from "../stats/StatsSidebar.tsx";
import { ItemCard, itemName } from "./ItemCard.tsx";
import { slotLabel } from "./itemArt.tsx";
import { ItemList, type ListedItem } from "./ItemList.tsx";
import styles from "./Items.module.css";
import { PasteDialog } from "./PasteDialog.tsx";
import { type SlotContent, SlotGrid } from "./SlotGrid.tsx";
import { useBuildXml } from "./useBuildXml.ts";
import { type ItemEditor, useItemEditor } from "./useItemEditor.ts";
import { type ReadsState, useItemReads } from "./useItemReads.ts";
import { equipTarget, isValidForSlot, validSlots } from "./slotRules.ts";

type Selection =
  | { readonly kind: "slot"; readonly slot: SlotName }
  | { readonly kind: "item"; readonly id: number };

const ITEMS_IGNORED = mechanicMessage("items");

function isSlot(name: string): name is SlotName {
  return SLOT_NAMES.some((slot) => slot === name);
}

function readable(xml: string): BuildItems | undefined {
  try {
    return readItems(xml);
  } catch (err: unknown) {
    if (err instanceof BuildXmlError) return undefined;
    throw err;
  }
}

function failedTitle(problem: BuildCodeProblem | undefined): string {
  switch (problem) {
    case "too-large":
      return "This build's code is too large to read its items.";
    case "base64":
    case "zlib":
      return "This build's code is damaged, so its items can't be shown.";
    case undefined:
      return "This build's items couldn't be read.";
  }
}

function Loading() {
  return (
    <div className={styles.columns} role="status">
      <div className={styles.grid}>
        {Array.from({ length: 8 }, (_, tile) => (
          <Skeleton key={tile} shape="block" width="72px" height="72px" />
        ))}
      </div>
      <div className={styles.itemList}>
        {Array.from({ length: 6 }, (_, row) => (
          <Skeleton key={row} shape="block" width="100%" height="48px" />
        ))}
      </div>
      <span className="visually-hidden">Reading the items…</span>
    </div>
  );
}

interface Model {
  readonly listed: readonly ListedItem[];
  readonly slots: ReadonlyMap<SlotName, SlotContent>;
  readonly slotOf: ReadonlyMap<number, SlotName>;
  readonly misplaced: ReadonlyMap<SlotName, ListedItem>;
  readonly mainHand: (slot: SlotName) => ParsedItem | undefined;
  readonly set: number | undefined;
}

function model(items: BuildItems, reads: ReadsState): Model {
  const readOf = (text: string) => (reads.kind === "ready" ? reads.reads.get(text) : undefined);
  const all = items.items.map((item) => ({
    id: item.id,
    text: item.text,
    read: readOf(item.text),
    socketed: items.socketed.has(item.id),
  }));
  const slots = new Map<SlotName, SlotContent>();
  const slotOf = new Map<number, SlotName>();
  const misplaced = new Map<SlotName, ListedItem>();
  const mainHand = (slot: SlotName) => {
    const read = slots.get(slot)?.read;
    return read?.kind === "Item" ? read : undefined;
  };
  for (const slot of SLOT_NAMES) {
    const item = all.find((entry) => entry.id === items.equipped.get(slot));
    if (item === undefined) continue;
    if (item.read?.kind === "Item" && !isValidForSlot(item.read, slot, mainHand)) {
      misplaced.set(slot, { ...item, slot: undefined });
      continue;
    }
    slots.set(slot, { text: item.text, read: item.read });
    if (!slotOf.has(item.id)) slotOf.set(item.id, slot);
  }
  const elsewhere = [...items.equipped].filter(([slot]) => !isSlot(slot));
  const listed = all.map((item) => ({
    ...item,
    slot: slotOf.get(item.id) ?? elsewhere.find(([, id]) => id === item.id)?.[0],
  }));
  return { listed, slots, slotOf, misplaced, mainHand, set: items.activeSet };
}

interface DetailProps {
  readonly model: Model;
  readonly selection: Selection | undefined;
  readonly preview: number | undefined;
  readonly lastSlot: SlotName | undefined;
  readonly editor: ItemEditor;
  readonly headingRef: RefObject<HTMLHeadingElement | null>;
}

function nameOf(item: ListedItem | SlotContent | undefined): string {
  const read = item?.read;
  return read?.kind === "Item" ? itemName(read) : "this item";
}

function removal(slot: SlotName, id: number | undefined, name: string, set: number | undefined) {
  return {
    edit: { kind: "unequip", slot, set } satisfies ItemEdit,
    undo:
      id === undefined
        ? undefined
        : {
            title: `Removed ${name}`,
            edit: { kind: "equip", item: id, slot, set } satisfies ItemEdit,
          },
  };
}

function Detail({ model: built, selection, preview, lastSlot, editor, headingRef }: DetailProps) {
  const { listed, slots, slotOf, misplaced, mainHand, set } = built;
  const headingId = useId();
  const targetId = useId();
  const [chosen, setChosen] = useState<SlotName>();
  const previewed = preview === undefined ? undefined : listed.find((item) => item.id === preview);
  if (previewed !== undefined) {
    return (
      <aside className={styles.detail} aria-label="Item preview">
        <ItemCard read={previewed.read} text={previewed.text} />
      </aside>
    );
  }
  if (selection === undefined) {
    return (
      <aside className={styles.detail} aria-label="Selected item">
        <p className="caption">Select a slot or an item to see it here.</p>
      </aside>
    );
  }
  const id = selection.kind === "item" ? selection.id : undefined;
  const item = id === undefined ? undefined : listed.find((entry) => entry.id === id);
  const slot =
    selection.kind === "slot" ? selection.slot : id === undefined ? undefined : slotOf.get(id);
  const content = selection.kind === "slot" ? slots.get(selection.slot) : item;
  if (content === undefined) {
    const left = slot === undefined ? undefined : misplaced.get(slot);
    return (
      <aside className={styles.detail} aria-labelledby={headingId}>
        <h2 id={headingId} ref={headingRef} tabIndex={-1} className={styles.columnTitle}>
          {slot === undefined ? "Item" : slotLabel(slot)}
        </h2>
        <p className="caption">Slot is empty</p>
        {left !== undefined && (
          <p className="caption">
            {`${nameOf(left)} can't go in this slot, so it is left out, as Path of Building does.`}
          </p>
        )}
      </aside>
    );
  }
  const copy = (
    <Button
      variant="ghost"
      onClick={() => {
        void navigator.clipboard.writeText(content.text).catch(() => undefined);
      }}
    >
      Copy item text
    </Button>
  );
  const card = (
    <ItemCard
      read={content.read}
      text={content.text}
      headingId={headingId}
      headingRef={headingRef}
    />
  );
  if (slot !== undefined) {
    const equippedId =
      selection.kind === "item" ? selection.id : listed.find((entry) => entry.slot === slot)?.id;
    const { edit, undo } = removal(slot, equippedId, nameOf(content), set);
    return (
      <aside className={styles.detail} aria-labelledby={headingId}>
        {card}
        <div className={styles.actions}>
          <Button
            variant="secondary"
            onClick={() => {
              void editor.edit(edit, undo);
            }}
          >
            Remove
          </Button>
          {copy}
        </div>
      </aside>
    );
  }
  const read = content.read;
  const valid = read?.kind === "Item" ? validSlots(read, mainHand) : [];
  const fallback =
    read?.kind === "Item"
      ? equipTarget(read, mainHand, (name) => !slots.has(name), lastSlot)
      : undefined;
  const target = chosen !== undefined && valid.includes(chosen) ? chosen : fallback;
  const replaced = target === undefined ? undefined : slots.get(target);
  return (
    <aside className={styles.detail} aria-labelledby={headingId}>
      {card}
      {target === undefined ? (
        <p className="caption">This item doesn&apos;t go in an equipment slot.</p>
      ) : (
        <>
          <div className={styles.compare}>
            <label htmlFor={targetId} className={styles.field}>
              Equip in
              <select
                id={targetId}
                value={target}
                className={styles.control}
                onChange={(event) => {
                  const value = event.target.value;
                  if (isSlot(value)) setChosen(value);
                }}
              >
                {valid.map((name) => (
                  <option key={name} value={name}>
                    {slotLabel(name)}
                  </option>
                ))}
              </select>
            </label>
            <p className="caption">
              {replaced === undefined ? "Slot is empty" : `Replaces ${nameOf(replaced)}`}
            </p>
          </div>
        </>
      )}
      <div className={styles.actions}>
        {target !== undefined && (
          <Button
            variant="primary"
            onClick={() => {
              if (id !== undefined)
                void editor.edit({ kind: "equip", item: id, slot: target, set });
            }}
          >
            Equip
          </Button>
        )}
        {copy}
      </div>
    </aside>
  );
}

interface ItemsBodyProps {
  readonly items: BuildItems;
  readonly editor: ItemEditor;
  readonly pasted: string | undefined;
  readonly onPaste: (text: string | undefined) => void;
}

function ItemsBody({ items, editor, pasted, onPaste }: ItemsBodyProps) {
  const reads = useItemReads(useMemo(() => items.items.map((item) => item.text), [items]));
  const [selection, setSelection] = useState<Selection>();
  const [preview, setPreview] = useState<number>();
  const [lastSlot, setLastSlot] = useState<SlotName>();
  const heading = useRef<HTMLHeadingElement>(null);
  const built = model(items, reads);
  const focusDetail = () => {
    requestAnimationFrame(() => {
      heading.current?.focus();
    });
  };
  const unequip = (slot: SlotName) => {
    const { edit, undo } = removal(
      slot,
      items.equipped.get(slot),
      nameOf(built.slots.get(slot)),
      built.set,
    );
    void editor.edit(edit, undo);
  };
  return (
    <>
      {reads.kind === "failed" && (
        <Banner tone="error" title="The items couldn't be read by the engine." />
      )}
      <div className={styles.columns}>
        <section className={styles.equipped} aria-label="Equipped">
          <h2 className={styles.columnTitle}>Equipped</h2>
          <SlotGrid
            contents={built.slots}
            selected={selection?.kind === "slot" ? selection.slot : undefined}
            onSelect={(slot) => {
              setSelection({ kind: "slot", slot });
              setLastSlot(slot);
              focusDetail();
            }}
            onUnequip={unequip}
          />
        </section>
        {items.items.length === 0 ? (
          <section className={cx(styles.all, styles.emptyState)} aria-label="All items">
            <strong>No items yet</strong>
            <p className="caption">Paste an item copied from the game or from trade.</p>
            <Button
              variant="primary"
              onClick={() => {
                onPaste("");
              }}
            >
              Paste item
            </Button>
          </section>
        ) : (
          <ItemList
            items={built.listed}
            selected={selection?.kind === "item" ? selection.id : undefined}
            onSelect={(id) => {
              setSelection({ kind: "item", id });
              setPreview(undefined);
              focusDetail();
            }}
            onPreview={setPreview}
            onEquip={(id) => {
              const read = built.listed.find((entry) => entry.id === id)?.read;
              if (read?.kind !== "Item") return;
              const slot = equipTarget(
                read,
                built.mainHand,
                (name) => !built.slots.has(name),
                lastSlot,
              );
              if (slot !== undefined)
                void editor.edit({ kind: "equip", item: id, slot, set: built.set });
            }}
          />
        )}
        <Detail
          key={
            selection === undefined
              ? "none"
              : selection.kind === "slot"
                ? selection.slot
                : selection.id
          }
          model={built}
          selection={selection}
          preview={preview}
          lastSlot={lastSlot}
          editor={editor}
          headingRef={heading}
        />
      </div>
      {pasted !== undefined && (
        <PasteDialog
          initialText={pasted}
          slots={built.slots}
          mainHand={built.mainHand}
          defaultSlot={
            selection?.kind === "slot"
              ? selection.slot
              : selection?.kind === "item"
                ? built.slotOf.get(selection.id)
                : undefined
          }
          onAdd={(text, slot) => editor.edit({ kind: "add", text, slot })}
          onClose={() => {
            onPaste(undefined);
          }}
        />
      )}
    </>
  );
}

function ItemsScreen({ build }: { readonly build: LoadedBuild }) {
  const titleId = useId();
  const setId = useId();
  const unavailableId = useId();
  const state = useBuildXml(build.input);
  const xml = state.kind === "ready" ? state.xml : "";
  const items = useMemo(() => (xml === "" ? undefined : readable(xml)), [xml]);
  const editor = useItemEditor(build.id);
  const [pasted, setPasted] = useState<string>();
  const readableItems = items !== undefined;

  useEffect(() => {
    if (!readableItems) return undefined;
    const onPaste = (event: ClipboardEvent) => {
      if (isTextField(event.target) || document.querySelector("dialog[open]") !== null) return;
      event.preventDefault();
      setPasted(event.clipboardData?.getData("text") ?? "");
    };
    document.addEventListener("paste", onPaste);
    return () => {
      document.removeEventListener("paste", onPaste);
    };
  }, [readableItems]);
  const ignored = build.result.diagnostics.some(
    (diagnostic) => diagnostic.message === ITEMS_IGNORED,
  );

  return (
    <section className={cx(styles.panel, glass.glass)} aria-labelledby={titleId}>
      <header className={styles.header}>
        <PageTitle id={titleId} className="display-small" documentTitle="Items · theory-craft">
          Items
        </PageTitle>
        {items !== undefined && items.sets.length > 1 && (
          <label className={styles.field} htmlFor={setId}>
            Item set
            <select
              id={setId}
              value={items.activeSet}
              className={styles.control}
              onChange={(event) => {
                void editor.edit({ kind: "setActiveSet", id: Number(event.target.value) });
              }}
            >
              {items.sets.map((set) => (
                <option key={set.id} value={set.id}>
                  {set.title ?? `Set ${String(set.id)}`}
                </option>
              ))}
            </select>
          </label>
        )}
        <Button
          variant="secondary"
          disabled={items === undefined}
          icon={<ClipboardPaste size={16} strokeWidth={1.5} aria-hidden="true" />}
          onClick={() => {
            setPasted("");
          }}
        >
          Paste item
        </Button>
        <Button
          variant="ghost"
          disabled
          aria-describedby={unavailableId}
          icon={<Plus size={16} strokeWidth={1.5} aria-hidden="true" />}
        >
          Create item
        </Button>
      </header>
      <p id={unavailableId} className="caption">
        Creating items needs the list of item bases and modifiers, which isn&apos;t available yet.
      </p>
      {ignored && <Banner tone="info" title={ITEMS_IGNORED} />}
      {state.kind === "loading" && <Loading />}
      {state.kind === "failed" && <Banner tone="error" title={failedTitle(state.problem)} />}
      {state.kind === "ready" && items === undefined && (
        <Banner tone="error" title={failedTitle(undefined)} />
      )}
      {items !== undefined && (
        <ItemsBody
          key={items.activeSet ?? 0}
          items={items}
          editor={editor}
          pasted={pasted}
          onPaste={setPasted}
        />
      )}
    </section>
  );
}

export function ItemsPage() {
  const { buildId } = useParams();
  const build = useBuildStore((s) => s.build);
  const history = useBuildStore((s) =>
    buildId === undefined ? undefined : s.kpiHistory.get(buildId),
  );
  if (buildId === undefined) return <Navigate to="/" replace />;
  if (build?.id !== buildId) return <OpeningBuild buildId={buildId} />;
  return (
    <div className={layout.layout}>
      <StatsSidebar result={build.result} history={history ?? {}} />
      <div className={layout.content}>
        <ItemsScreen key={build.id} build={build} />
      </div>
    </div>
  );
}
