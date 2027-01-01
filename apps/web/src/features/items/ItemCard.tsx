import type { CSSProperties, ReactNode, Ref } from "react";

import type { ItemLine, ItemRarity, ItemRead, ParsedItem } from "../../engine/contract.ts";
import { cx } from "../../ui/cx.ts";
import { Tag } from "../../ui/Tag.tsx";
import { useItemArt } from "./itemArt.tsx";
import styles from "./ItemCard.module.css";

type Unreadable = Extract<ItemRead, { readonly kind: "Unreadable" }>;

const RARITY_WORD: Readonly<Record<ItemRarity, string>> = {
  NORMAL: "Normal",
  MAGIC: "Magic",
  RARE: "Rare",
  UNIQUE: "Unique",
  RELIC: "Relic",
};

const RARITY_CLASS: Readonly<Record<ItemRarity, string | undefined>> = {
  NORMAL: styles.normal,
  MAGIC: styles.magic,
  RARE: styles.rare,
  UNIQUE: styles.unique,
  RELIC: styles.unique,
};

const UNREADABLE_REASON: Readonly<Record<Unreadable["reason"], string>> = {
  TooLarge: "The item text is too long.",
  TooManyLines: "The item text has too many lines.",
  NoBase: "No line names an item base in the game data.",
  BudgetExceeded: "Reading the item took too long.",
  ModSource: "A modifier line couldn't be read.",
  UnevenRuneValues: "Its socketed rune lines don't agree.",
  UnscalableRuneMod: "A socketed rune line can't be scaled.",
  Other: "The engine couldn't read it.",
};

export function rarityWord(rarity: ItemRarity): string {
  return RARITY_WORD[rarity];
}

export function rarityClass(rarity: ItemRarity): string | undefined {
  return RARITY_CLASS[rarity];
}

export function itemName(item: ParsedItem): string {
  return item.title ?? item.name;
}

function lineClass(line: ItemLine): string | undefined {
  if (!line.supported) return styles.unsupported;
  if (line.section === "Enchant") return styles.enchant;
  if (line.section === "Rune") return styles.rune;
  if (line.section === "Implicit") return styles.implicit;
  if (line.flags.includes("fractured")) return styles.fractured;
  if (line.flags.includes("desecrated")) return styles.desecrated;
  return styles.explicit;
}

function Lines({ lines }: { readonly lines: readonly ItemLine[] }) {
  return (
    <ul className={styles.lines}>
      {lines.map((line, index) => (
        <li key={index} className={lineClass(line)}>
          {line.text}
          {line.flags.includes("crafted") && <span className="visually-hidden"> (crafted)</span>}
          {!line.supported && <Tag tone="warning">Not supported</Tag>}
        </li>
      ))}
    </ul>
  );
}

function sections(item: ParsedItem): ReactNode[] {
  const of = (...names: readonly ItemLine["section"][]) =>
    item.lines.filter((line) => names.includes(line.section));
  const properties = [
    item.quality === null || item.quality <= 0 ? undefined : `Quality: +${String(item.quality)}%`,
    item.itemLevel === null ? undefined : `Item Level: ${String(item.itemLevel)}`,
  ].filter((line) => line !== undefined);
  const states = [
    item.mirrored && "Mirrored",
    item.sanctified && "Sanctified",
    item.doubleCorrupted ? "Twice Corrupted" : item.corrupted && "Corrupted",
  ].filter((line) => line !== false);
  const groups = [of("ClassRequirement"), of("Enchant", "Rune"), of("Implicit"), of("Explicit")];
  return [
    properties.length > 0 && (
      <ul key="properties" className={styles.lines}>
        {properties.map((line) => (
          <li key={line} className={styles.property}>
            {line}
          </li>
        ))}
      </ul>
    ),
    ...groups.map((lines, index) => lines.length > 0 && <Lines key={index} lines={lines} />),
    states.length > 0 && (
      <ul key="states" className={styles.lines}>
        {states.map((line) => (
          <li key={line} className={styles.corrupted}>
            {line}
          </li>
        ))}
      </ul>
    ),
  ].filter((section) => section !== false);
}

interface ItemCardProps {
  readonly read: ItemRead | undefined;
  readonly text: string;
  readonly headingId?: string;
  readonly headingRef?: Ref<HTMLHeadingElement>;
  readonly tags?: ReactNode;
  readonly footer?: ReactNode;
}

export function ItemCard({ read, text, headingId, headingRef, tags, footer }: ItemCardProps) {
  const art = useItemArt();
  if (read === undefined) {
    return (
      <article className={cx(styles.card, styles.loading)} aria-busy="true">
        <h2 id={headingId} ref={headingRef} tabIndex={-1} className="visually-hidden">
          Reading the item…
        </h2>
        <span className={styles.skeletonHeader} aria-hidden="true" />
        {Array.from({ length: 6 }, (_, row) => (
          <span key={row} className={styles.skeletonLine} aria-hidden="true" />
        ))}
      </article>
    );
  }
  if (read.kind === "Unreadable") {
    return (
      <article className={cx(styles.card, styles.error)}>
        <header className={styles.header}>
          <h2 id={headingId} ref={headingRef} tabIndex={-1} className={styles.name}>
            Unreadable item
          </h2>
        </header>
        <div className={styles.body}>
          <p>{UNREADABLE_REASON[read.reason]}</p>
          <pre className={styles.raw}>{text}</pre>
          {footer}
        </div>
      </article>
    );
  }
  const header = art.header(read.rarity);
  const separator = art.separator(read.rarity);
  const headerStyle: CSSProperties | undefined =
    header === undefined
      ? undefined
      : {
          backgroundImage: `url("${header.left}"), url("${header.right}"), url("${header.middle}")`,
        };
  const separatorStyle: CSSProperties | undefined =
    separator === undefined ? undefined : { backgroundImage: `url("${separator}")` };
  const body = sections(read);
  return (
    <article className={cx(styles.card, rarityClass(read.rarity))}>
      <header
        className={cx(styles.header, header !== undefined && styles.headerArt)}
        style={headerStyle}
      >
        <span className={styles.rarity}>{rarityWord(read.rarity)}</span>
        <h2 id={headingId} ref={headingRef} tabIndex={-1} className={styles.name}>
          {itemName(read)}
        </h2>
        {read.title !== null && <p className={styles.base}>{read.baseName}</p>}
      </header>
      <div className={styles.body}>
        {tags !== undefined && <div className={styles.tags}>{tags}</div>}
        {body.map((section, index) => (
          <div key={index} className={styles.section}>
            {index > 0 && (
              <hr
                className={cx(styles.separator, separator !== undefined && styles.separatorArt)}
                style={separatorStyle}
              />
            )}
            {section}
          </div>
        ))}
        {footer}
      </div>
    </article>
  );
}
