import type { Breakdown, Contribution } from "../../engine/contract.ts";
import { groupThousands } from "../../lib/format/formatStat.ts";
import { typeset } from "../../lib/format/typography.ts";

export type SectionId =
  "base" | "flat" | "conversion" | "extra" | "inc" | "more" | "total" | "override" | "max";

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
  conversion: "Converted",
  extra: "Extra",
  inc: "Increased and reduced",
  more: "More and less",
  total: "Added after scaling",
  override: "Override",
  max: "Maximum",
};

const SECTION_ORDER: readonly SectionId[] = [
  "base",
  "flat",
  "conversion",
  "extra",
  "inc",
  "more",
  "total",
  "override",
  "max",
];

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

/** Read a contribution's source as its display name (the engine's name for it when it has one), kind and filter group. */
export function parseSource({
  source,
  sourceName,
}: Pick<Contribution, "source" | "sourceName">): ParsedSource {
  if (source === null) return { name: "Unknown source", kind: "Other", group: "other" };
  const colon = source.indexOf(":");
  const category = colon < 0 ? source : source.slice(0, colon);
  const rest = colon < 0 ? "" : source.slice(colon + 1).trim();
  const known = Object.hasOwn(CATEGORIES, category) ? CATEGORIES[category] : undefined;
  return {
    name: sourceName ?? (rest === "" ? category : rest),
    kind: known?.kind ?? category,
    group: known?.group ?? "other",
  };
}

function sectionOf(contribution: Contribution): SectionId {
  switch (contribution.term) {
    case "Maximum":
      return "max";
    case "Extra":
      return "extra";
    case "Total":
      return "total";
    case "Conversion":
      return "conversion";
    case "Value":
      break;
    default: {
      const unreachable: never = contribution.term;
      throw new Error(`unknown term ${String(unreachable)}`);
    }
  }
  switch (contribution.kind) {
    case "Base":
      return parseSource(contribution).group === "base" ? "base" : "flat";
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

function number(value: number, digits = 2): string {
  const factor = 10 ** digits;
  return typeset(groupThousands(String(Math.round(value * factor) / factor)));
}

function signed(value: number, suffix = ""): string {
  return `${value >= 0 ? "+" : ""}${number(value)}${suffix}`;
}

const sum = (values: readonly number[]): number => values.reduce((total, v) => total + v, 0);

const product = (values: readonly number[]): number =>
  values.reduce((total, v) => total * (1 + v / 100), 1);

const PERCENT: ReadonlySet<SectionId> = new Set(["inc", "conversion"]);

function rowValue(section: SectionId, contribution: Contribution): string {
  const { kind, value } = contribution;
  if (kind === "Override") return number(value);
  if (PERCENT.has(section)) return signed(value, "%");
  if (section === "more") return `×${number(1 + value / 100, 4)}`;
  return signed(value);
}

function sectionTotal(section: SectionId, contributions: readonly Contribution[]): string {
  const values = contributions.map((c) => c.value);
  const override = contributions.find((c) => c.kind === "Override");
  if (override !== undefined) return number(override.value);
  if (PERCENT.has(section)) return signed(sum(values), "%");
  if (section === "more") return `×${number(product(values), 4)}`;
  if (section === "max") return number(sum(values));
  return signed(sum(values));
}

/**
 * Group a breakdown into its sections in display order, each sorted by magnitude, keeping only the
 * rows whose source group is in `groups` (all when empty). `cap` is the maximum the engine used,
 * which the unfiltered Maximum section shows as its total.
 */
export function toSections(
  breakdown: NonNullable<Breakdown>,
  groups: ReadonlySet<SourceGroup> = new Set(),
  cap?: number,
): BreakdownSection[] {
  const entries = breakdown.map((contribution, index) => ({
    contribution,
    index,
    section: sectionOf(contribution),
    source: parseSource(contribution),
  }));
  return SECTION_ORDER.flatMap((id) => {
    const all = entries.filter((entry) => entry.section === id);
    const shown = all.filter(({ source }) => groups.size === 0 || groups.has(source.group));
    if (shown.length === 0) return [];
    const largest = Math.max(...shown.map(({ contribution }) => Math.abs(contribution.value)));
    const rows = shown
      .toSorted((a, b) => Math.abs(b.contribution.value) - Math.abs(a.contribution.value))
      .map(({ contribution, index, source }) => ({
        key: String(index),
        value: rowValue(id, contribution),
        name: source.name,
        kind: source.kind,
        group: source.group,
        tags: contribution.tags,
        share: largest === 0 ? 0 : Math.abs(contribution.value) / largest,
      }));
    const total =
      id === "max" && cap !== undefined && groups.size === 0
        ? number(cap)
        : sectionTotal(
            id,
            shown.map(({ contribution }) => contribution),
          );
    return [{ id, title: SECTION_TITLES[id], total, rows }];
  });
}

export type FormulaToken =
  | { readonly kind: "operator"; readonly text: string }
  | { readonly kind: "term"; readonly text: string; readonly role: string };

const op = (text: string): FormulaToken => ({ kind: "operator", text });
const term = (text: string, role: string): FormulaToken => ({ kind: "term", text, role });

function percentFactor(sign: "+" | "−", value: number): string {
  return `1 ${value < 0 ? (sign === "+" ? "−" : "+") : sign} ${number(Math.abs(value))}%`;
}

function reproduces(computed: number, raw: number): boolean {
  return [Math.round(computed), Math.trunc(computed)].includes(raw);
}

/**
 * The equation that combines a breakdown into its stat, `raw`: `(base + flat) × (1 + inc) ×
 * more`, with a pool's conversion, extra and added-after-scaling terms. When the terms do not
 * reproduce `raw`, a resistance shows the maximum that caps it (`cap`, the one the engine used,
 * when given), and anything else `+ other terms`, so the strip never claims an equality that does
 * not hold.
 */
export function formula(
  breakdown: NonNullable<Breakdown>,
  raw: number,
  cap?: number,
): FormulaToken[] {
  const of = (section: SectionId) => breakdown.filter((c) => sectionOf(c) === section);
  const values = (section: SectionId) => of(section).map((c) => c.value);
  const override = of("override")[0]?.value;
  const maxOverride = of("max").find((c) => c.kind === "Override")?.value;
  const max = cap ?? (of("max").length === 0 ? undefined : (maxOverride ?? sum(values("max"))));
  let computed: number;
  let tokens: FormulaToken[];
  if (override === undefined) {
    const [base, flat] = [sum(values("base")), sum(values("flat"))];
    const conversion = Math.min(sum(values("conversion")), 100);
    const extra = sum(values("extra"));
    const [increased, more, total] = [
      sum(values("inc")),
      product(values("more")),
      sum(values("total")),
    ];
    computed =
      ((base + flat) * (1 - conversion / 100) + extra) * (1 + increased / 100) * more + total;
    const sums = [term(number(base), "base"), term(number(flat), "flat")].filter(
      (_, at) => [base, flat][at] !== 0,
    );
    const [first = term("0", "base"), second] = sums;
    tokens = second === undefined ? [first] : [op("("), first, op("+"), second, op(")")];
    if (conversion !== 0) tokens.push(op("×"), term(percentFactor("−", conversion), "conv"));
    if (extra !== 0) tokens = [op("("), ...tokens, op("+"), term(number(extra), "extra"), op(")")];
    if (increased !== 0) tokens.push(op("×"), term(percentFactor("+", increased), "inc"));
    if (more !== 1) tokens.push(op("×"), term(number(more, 4), "more"));
    if (total !== 0) tokens.push(op("+"), term(number(total), "total"));
  } else {
    computed = override;
    tokens = [term(number(override), "override")];
  }
  if (!reproduces(computed, raw) && max !== undefined) {
    tokens.push(op("capped at"), term(number(max), "max"));
    computed = Math.min(Math.trunc(computed), max);
  }
  if (!reproduces(computed, raw)) tokens.push(op("+"), term("other terms", "not shown"));
  tokens.push(op("="), term(number(raw), "value"));
  return tokens;
}

/** Count the contributions of each source group present in the breakdown, in chip order. */
export function groupCounts(breakdown: NonNullable<Breakdown>): [SourceGroup, number][] {
  const counts = new Map<SourceGroup, number>();
  for (const contribution of breakdown) {
    const { group } = parseSource(contribution);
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
