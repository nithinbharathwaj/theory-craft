import type {
  ConfigControl,
  ConfigGate,
  ConfigOption,
  ConfigSection,
  ConfigValue,
} from "../../engine/contract.ts";
import type { SavedConfig } from "./configXml.ts";

export type Relevance = "relevant" | "irrelevant" | "unknown";

export const NOT_RELEVANT = "Doesn't affect this build";

export const PRESET_PLACEHOLDER_VARS: ReadonlySet<string> = new Set([
  "enemyLevel",
  "enemySpeed",
  "enemyCritChance",
  "enemyCritDamage",
  "enemyLightningResist",
  "enemyColdResist",
  "enemyFireResist",
  "enemyChaosResist",
  "enemyPhysicalDamage",
  "enemyLightningDamage",
  "enemyColdDamage",
  "enemyFireDamage",
  "enemyChaosDamage",
  "enemyPhysicalOverwhelm",
  "enemyLightningPen",
  "enemyColdPen",
  "enemyFirePen",
  "enemyArmour",
  "enemyEvasion",
  "enemyRadius",
]);

export type ConfigUsage = ReadonlyMap<ConfigGate["kind"], ReadonlySet<string>>;

export interface BuildFacts {
  readonly usage: ConfigUsage;
  readonly placeholders: ReadonlyMap<string, number>;
}

export const NO_FACTS: BuildFacts = { usage: new Map(), placeholders: new Map() };

interface VarDefault {
  readonly value: ConfigValue;
  readonly placeholder: number | null;
}

export type ConfigDefaults = ReadonlyMap<string, VarDefault>;

export interface OptionState {
  readonly saved: ConfigValue | undefined;
  readonly defaultValue: ConfigValue;
  readonly defaultKnown: boolean;
  readonly changed: boolean;
  readonly relevance: Relevance;
}

export interface RowView {
  readonly key: string;
  readonly option: ConfigOption;
  readonly state: OptionState;
  readonly dimmed: boolean;
  readonly note: string | undefined;
}

export interface GroupView {
  readonly key: string;
  readonly label: string | undefined;
  readonly dimmed: boolean;
  readonly rows: readonly RowView[];
}

export interface SectionView {
  readonly title: string;
  readonly column: number;
  readonly groups: readonly GroupView[];
}

export interface ConfigFilters {
  readonly query: string;
  readonly changedOnly: boolean;
  readonly showAll: boolean;
}

export function configDefaults(sections: readonly ConfigSection[]): ConfigDefaults {
  const defaults = new Map<string, VarDefault>();
  for (const option of options(sections)) {
    defaults.set(option.var, {
      value: option.defaultValue,
      placeholder: option.defaultPlaceholder,
    });
  }
  return defaults;
}

function options(sections: readonly ConfigSection[]): ConfigOption[] {
  return sections.flatMap((section) =>
    section.entries.flatMap((entry) => (entry.kind === "option" ? [entry] : [])),
  );
}

function defaultOf(
  name: string,
  defaults: ConfigDefaults,
  saved: SavedConfig,
  facts: BuildFacts,
): { readonly value: ConfigValue; readonly known: boolean } {
  const live = facts.placeholders.get(name);
  if (live !== undefined) return { value: live, known: true };
  const fallback = defaults.get(name);
  const value = saved.placeholders.get(name) ?? fallback?.placeholder ?? fallback?.value ?? false;
  return { value, known: !PRESET_PLACEHOLDER_VARS.has(name) };
}

function gateHolds(gate: ConfigGate, saved: SavedConfig, usage: ConfigUsage): boolean | undefined {
  if (gate.kind === "Option") {
    return gate.names.some((name) => {
      const value = saved.inputs.get(name);
      return value !== undefined && value !== false;
    });
  }
  const used = usage.get(gate.kind);
  return used === undefined ? undefined : gate.names.some((name) => used.has(name));
}

function relevance(
  gates: readonly ConfigGate[],
  saved: SavedConfig,
  usage: ConfigUsage,
): Relevance {
  const holds = gates.map((gate) => gateHolds(gate, saved, usage));
  if (holds.includes(false)) return "irrelevant";
  return holds.includes(undefined) ? "unknown" : "relevant";
}

export function optionState(
  option: ConfigOption,
  saved: SavedConfig,
  defaults: ConfigDefaults,
  facts: BuildFacts = NO_FACTS,
): OptionState {
  const value = saved.inputs.get(option.var);
  const fallback = defaultOf(option.var, defaults, saved, facts);
  return {
    saved: value,
    defaultValue: fallback.value,
    defaultKnown: fallback.known,
    changed: value !== undefined && (!fallback.known || value !== fallback.value),
    relevance: relevance(option.gates, saved, facts.usage),
  };
}

export function changedInputs(
  sections: readonly ConfigSection[],
  saved: SavedConfig,
  defaults: ConfigDefaults,
  facts: BuildFacts = NO_FACTS,
): ReadonlySet<string> {
  return new Set(
    options(sections)
      .filter((option) => optionState(option, saved, defaults, facts).changed)
      .map((option) => option.var),
  );
}

function row(
  option: ConfigOption,
  key: string,
  saved: SavedConfig,
  defaults: ConfigDefaults,
  filters: ConfigFilters,
  facts: BuildFacts,
): RowView | undefined {
  const state = optionState(option, saved, defaults, facts);
  if (filters.changedOnly && !state.changed) return undefined;
  const query = filters.query.trim().toLowerCase();
  if (query !== "" && !option.label.toLowerCase().includes(query)) return undefined;
  const shown = state.relevance !== "irrelevant" || (state.changed && !option.hideIfInvalid);
  const parentGated = option.gates.some((gate) => gate.kind === "Option");
  if (!shown && (!filters.showAll || option.legacy || parentGated)) return undefined;
  const note = state.relevance === "irrelevant" ? NOT_RELEVANT : undefined;
  return { key, option, state, dimmed: !shown, note };
}

interface Group {
  readonly key: string;
  readonly label: string | undefined;
  readonly rows: RowView[];
}

function groups(
  section: ConfigSection,
  saved: SavedConfig,
  defaults: ConfigDefaults,
  filters: ConfigFilters,
  facts: BuildFacts,
): GroupView[] {
  let current: Group = { key: `${section.title}:start`, label: undefined, rows: [] };
  const all = [current];
  section.entries.forEach((entry, index) => {
    const key = `${section.title}:${String(index)}`;
    if (entry.kind === "label") {
      current = { key, label: entry.text, rows: [] };
      all.push(current);
      return;
    }
    const view = row(entry, key, saved, defaults, filters, facts);
    if (view !== undefined) current.rows.push(view);
  });
  return all
    .filter((group) => group.rows.length > 0)
    .map((group) => ({ ...group, dimmed: group.rows.every((view) => view.dimmed) }));
}

export function viewSections(
  sections: readonly ConfigSection[],
  saved: SavedConfig,
  defaults: ConfigDefaults,
  filters: ConfigFilters,
  facts: BuildFacts = NO_FACTS,
): readonly SectionView[] {
  return sections
    .map((section) => ({
      title: sentenceCase(section.title),
      column: section.column,
      groups: groups(section, saved, defaults, filters, facts),
    }))
    .filter((section) => section.groups.length > 0);
}

export function sentenceCase(title: string): string {
  return title
    .split(" ")
    .map((word, index) => (index > 0 && /^[A-Z][a-z]+$/.test(word) ? word.toLowerCase() : word))
    .join(" ");
}

export function describeValue(control: ConfigControl, value: ConfigValue): string {
  if (control.kind === "list") {
    return control.items.find((item) => item.value === value)?.label ?? String(value);
  }
  if (typeof value === "boolean") return value ? "on" : "off";
  return String(value);
}

export type NumberKind = Extract<
  ConfigControl["kind"],
  "count" | "countAllowZero" | "integer" | "float"
>;

export type NumberEntry =
  | { readonly ok: true; readonly value: number | undefined }
  | { readonly ok: false; readonly message: string };

const NUMBER_RULES: Readonly<
  Record<NumberKind, { readonly pattern: RegExp; readonly message: string }>
> = {
  count: { pattern: /^\d{1,7}$/, message: "Enter a whole number from 0 to 9999999." },
  countAllowZero: {
    pattern: /^-?\d{1,6}$|^\d{7}$/,
    message: "Enter a whole number from -999999 to 9999999.",
  },
  integer: {
    pattern: /^-?\d{1,6}$|^\d{7}$/,
    message: "Enter a whole number from -999999 to 9999999.",
  },
  float: {
    pattern: /^(?=.{1,7}$)(\d+\.?\d*|\.\d+)$/,
    message: "Enter a number from 0 to 9999999.",
  },
};

export function parseNumberEntry(kind: NumberKind, text: string): NumberEntry {
  const trimmed = text.trim();
  if (trimmed === "") return { ok: true, value: undefined };
  const rule = NUMBER_RULES[kind];
  return rule.pattern.test(trimmed)
    ? { ok: true, value: Number(trimmed) }
    : { ok: false, message: rule.message };
}

export function inputToSave(
  value: ConfigValue | undefined,
  state: OptionState,
): ConfigValue | undefined {
  return state.defaultKnown && value === state.defaultValue ? undefined : value;
}

export function withInputs(
  saved: SavedConfig,
  changes: ReadonlyMap<string, ConfigValue | undefined>,
): SavedConfig {
  const inputs = new Map(saved.inputs);
  for (const [name, value] of changes) {
    if (value === undefined) inputs.delete(name);
    else inputs.set(name, value);
  }
  return { inputs, placeholders: saved.placeholders };
}
