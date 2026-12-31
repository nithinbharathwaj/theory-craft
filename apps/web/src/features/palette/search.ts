export type PaletteGroupName = "Commands" | "Examples" | "Classes";

export const GROUP_ORDER: readonly PaletteGroupName[] = ["Commands", "Examples", "Classes"];

export type PaletteAction =
  | { readonly kind: "navigate"; readonly to: string }
  | { readonly kind: "example"; readonly code: string }
  | { readonly kind: "shortcuts" }
  | { readonly kind: "planner-file" };

export interface PaletteItem {
  readonly id: string;
  readonly group: PaletteGroupName;
  readonly label: string;
  readonly context?: string;
  readonly action: PaletteAction;
}

export interface Highlight {
  readonly start: number;
  readonly end: number;
}

export interface PaletteMatch {
  readonly item: PaletteItem;
  readonly highlight: Highlight | undefined;
}

export interface PaletteGroup {
  readonly name: PaletteGroupName;
  readonly matches: readonly PaletteMatch[];
}

const RANKED_FROM = 2;
const SHORT_QUERY_LIMIT = 6;
const EMPTY_QUERY_CLASSES = 3;

function isWordStart(text: string, index: number): boolean {
  return index === 0 || /[\s:,·-]/.test(text.charAt(index - 1));
}

function bestIndex(text: string, query: string): number {
  let first = -1;
  for (let at = text.indexOf(query); at >= 0; at = text.indexOf(query, at + 1)) {
    if (isWordStart(text, at)) return at;
    if (first < 0) first = at;
  }
  return first;
}

interface Scored extends PaletteMatch {
  readonly score: number;
}

function scoreItem(item: PaletteItem, query: string): Scored | undefined {
  const needle = query.toLowerCase();
  const label = item.label.toLowerCase();
  const at = bestIndex(label, needle);
  if (at >= 0) {
    const score = 3000 - at + (isWordStart(label, at) ? 1000 : 0);
    return { item, highlight: { start: at, end: at + needle.length }, score };
  }
  if (item.context?.toLowerCase().includes(needle) === true) {
    return { item, highlight: undefined, score: 0 };
  }
  return undefined;
}

function limit(group: PaletteGroupName, query: string): number {
  if (query.length >= RANKED_FROM) return Number.POSITIVE_INFINITY;
  if (query === "" && group === "Classes") return EMPTY_QUERY_CLASSES;
  return SHORT_QUERY_LIMIT;
}

/**
 * Filter and rank `items` by `rawQuery`, grouped in the fixed group order.
 * An empty query keeps input order. Each group is capped.
 */
export function searchPalette(items: readonly PaletteItem[], rawQuery: string): PaletteGroup[] {
  const query = rawQuery.trim();
  return GROUP_ORDER.flatMap((name) => {
    const inGroup = items.filter((item) => item.group === name);
    const scored =
      query === ""
        ? inGroup.map((item) => ({ item, highlight: undefined, score: 0 }))
        : inGroup
            .flatMap((item) => scoreItem(item, query) ?? [])
            .toSorted((a, b) => b.score - a.score);
    const matches = scored
      .slice(0, limit(name, query))
      .map(({ item, highlight }) => ({ item, highlight }));
    return matches.length === 0 ? [] : [{ name, matches }];
  });
}
