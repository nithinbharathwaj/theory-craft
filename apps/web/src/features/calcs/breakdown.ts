import type { Breakdown, Contribution } from "../../engine/contract.ts";
import { groupThousands } from "../../lib/format/formatStat.ts";
import { typeset } from "../../lib/format/typography.ts";

export type SectionId = "base" | "flat" | "inc" | "more" | "override";

export type SourceGroup = "tree" | "items" | "skills" | "config" | "base" | "other";

export interface BreakdownRow {
  readonly key: string;
  readonly value: string;
  readonly name: string;
  readonly kind: string;
  readonly group: SourceGroup;
  readonly tags: readonly string[];
  readonly share: number;
}

export interface BreakdownSection {
  readonly id: SectionId;
  readonly title: string;
  readonly total: string;
  readonly rows: readonly BreakdownRow[];
}

export const SECTION_TITLES: Readonly<Record<SectionId, string>> = {
  base: "Base",
  flat: "Flat",
  inc: "Increased and reduced",
  more: "More and less",
  override: "Override",
};

const SECTION_ORDER: readonly SectionId[] = ["base", "flat", "inc", "more", "override"];

export const GROUP_LABELS: Readonly<Record<SourceGroup, string>> = {
  tree: "Tree",
  items: "Items",
  skills: "Skills",
  config: "Config",
  base: "Base",
  other: "Other",
};

const CATEGORIES: Readonly<Record<string, { readonly group: SourceGroup; readonly kind: string }>> =
  {
    Tree: { group: "tree", kind: "Tree" },
    Item: { group: "items", kind: "Item" },
    Skill: { group: "skills", kind: "Gem" },
    Config: { group: "config", kind: "Config" },
    Custom: { group: "config", kind: "Config" },
    Base: { group: "base", kind: "Base" },
  };

interface ParsedSource {
  readonly name: string;
  readonly kind: string;
  readonly group: SourceGroup;
}

export function parseSource(source: string | null): ParsedSource {
  if (source === null) return { name: "Unknown source", kind: "Other", group: "other" };
  const colon = source.indexOf(":");
  const category = colon < 0 ? source : source.slice(0, colon);
  const rest = colon < 0 ? "" : source.slice(colon + 1).trim();
  const known = Object.hasOwn(CATEGORIES, category) ? CATEGORIES[category] : undefined;
  return {
    name: rest === "" ? category : rest,
    kind: known?.kind ?? category,
    group: known?.group ?? "other",
  };
}

function sectionOf(contribution: Contribution): SectionId {
  switch (contribution.kind) {
    case "Base":
      return parseSource(contribution.source).group === "base" ? "base" : "flat";
    case "Inc":
      return "inc";
    case "More":
      return "more";
    case "Override":
      return "override";
    default: {
      const unreachable: never = contribution.kind;
      throw new Error(`unknown contribution kind ${String(unreachable)}`);
    }
  }
}

function number(value: number, digits: number): string {
  const factor = 10 ** digits;
  return typeset(groupThousands(String(Math.round(value * factor) / factor)));
}

function signed(value: number, suffix = ""): string {
  return `${value >= 0 ? "+" : ""}${number(value, 2)}${suffix}`;
}

function multiplier(factor: number): string {
  return `×${number(factor, 4)}`;
}

function rowValue(section: SectionId, value: number): string {
  switch (section) {
    case "base":
    case "flat":
      return signed(value);
    case "inc":
      return signed(value, "%");
    case "more":
      return multiplier(1 + value / 100);
    case "override":
      return number(value, 2);
    default: {
      const unreachable: never = section;
      throw new Error(`unknown section ${String(unreachable)}`);
    }
  }
}

function sectionTotal(section: SectionId, values: readonly number[]): string {
  switch (section) {
    case "base":
    case "flat":
      return signed(values.reduce((sum, value) => sum + value, 0));
    case "inc":
      return signed(
        values.reduce((sum, value) => sum + value, 0),
        "%",
      );
    case "more":
      return multiplier(values.reduce((product, value) => product * (1 + value / 100), 1));
    case "override":
      return number(values[0] ?? 0, 2);
    default: {
      const unreachable: never = section;
      throw new Error(`unknown section ${String(unreachable)}`);
    }
  }
}

/** Group a breakdown into its sections in display order, each sorted by magnitude, keeping only the rows whose source group is in `groups` (all when empty). */
export function toSections(
  breakdown: NonNullable<Breakdown>,
  groups: ReadonlySet<SourceGroup> = new Set(),
): BreakdownSection[] {
  return SECTION_ORDER.flatMap((id) => {
    const entries = breakdown
      .map((contribution, index) => ({
        contribution,
        index,
        source: parseSource(contribution.source),
      }))
      .filter(
        ({ contribution, source }) =>
          sectionOf(contribution) === id && (groups.size === 0 || groups.has(source.group)),
      );
    if (entries.length === 0) return [];
    const largest = Math.max(...entries.map(({ contribution }) => Math.abs(contribution.value)));
    const rows = entries
      .toSorted((a, b) => Math.abs(b.contribution.value) - Math.abs(a.contribution.value))
      .map(({ contribution, index, source }) => ({
        key: String(index),
        value: rowValue(id, contribution.value),
        name: source.name,
        kind: source.kind,
        group: source.group,
        tags: contribution.tags,
        share: largest === 0 ? 0 : Math.abs(contribution.value) / largest,
      }));
    const values = entries.map(({ contribution }) => contribution.value);
    return [{ id, title: SECTION_TITLES[id], total: sectionTotal(id, values), rows }];
  });
}

/** Count the contributions of each source group present in the breakdown, in chip order. */
export function groupCounts(breakdown: NonNullable<Breakdown>): [SourceGroup, number][] {
  const counts = new Map<SourceGroup, number>();
  for (const contribution of breakdown) {
    const { group } = parseSource(contribution.source);
    counts.set(group, (counts.get(group) ?? 0) + 1);
  }
  const order: readonly SourceGroup[] = ["tree", "items", "skills", "config", "base", "other"];
  return order.flatMap((group) => {
    const count = counts.get(group);
    return count === undefined ? [] : [[group, count]];
  });
}

/** Write a breakdown as a plain-text table for bug reports. */
export function breakdownText(
  label: string,
  value: string,
  sections: readonly BreakdownSection[],
): string {
  const lines = [`${label}: ${value}`];
  for (const section of sections) {
    lines.push("", `${section.title} (${section.total})`);
    for (const row of section.rows) {
      const tags = row.tags.length === 0 ? "" : ` [${row.tags.join(", ")}]`;
      lines.push(`  ${row.value}\t${row.name} · ${row.kind}${tags}`);
    }
  }
  return lines.join("\n");
}
