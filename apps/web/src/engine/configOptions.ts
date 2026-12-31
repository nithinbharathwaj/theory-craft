import { z } from "zod";

import {
  CONFIG_GATE_KINDS,
  type ConfigControl,
  type ConfigGate,
  type ConfigOption,
  type ConfigSection,
  ConfigSectionListSchema,
  type ConfigValue,
  ConfigValueSchema,
} from "./contract.ts";

const NamesSchema = z
  .union([z.string(), z.number(), z.array(z.union([z.string(), z.number()]))])
  .transform((names) => (Array.isArray(names) ? names : [names]).map(String));

const SectionRecordSchema = z.object({ section: z.string(), col: z.number() });

const OptionRecordSchema = z
  .looseObject({
    var: z.string(),
    type: z.enum(["check", "count", "countAllowZero", "integer", "float", "list", "text"]),
    label: z.string().optional(),
    tooltip: z.unknown().optional(),
    list: z.array(z.object({ label: z.string(), val: ConfigValueSchema })).optional(),
    defaultIndex: z.number().int().positive().optional(),
    defaultState: ConfigValueSchema.optional(),
    defaultPlaceholderState: z.number().optional(),
    legacy: z.boolean().optional(),
    hideIfInvalid: z.boolean().optional(),
  })
  .refine((record) => record.type !== "list" || (record.list ?? []).length > 0, {
    error: "a list option needs items",
  });

const LabelRecordSchema = z.looseObject({ label: z.string() });

type OptionRecord = z.infer<typeof OptionRecordSchema>;

export function stripEscapes(text: string): string {
  return text.replace(/\^(x[0-9A-Fa-f]{6}|[0-9])/g, "");
}

function gates(record: Readonly<Record<string, unknown>>): readonly ConfigGate[] {
  return CONFIG_GATE_KINDS.flatMap((kind) => {
    const raw = record[`if${kind}`];
    return raw === undefined ? [] : [{ kind, names: NamesSchema.parse(raw) }];
  });
}

function control(record: OptionRecord): ConfigControl {
  if (record.type !== "list") return { kind: record.type };
  const items = (record.list ?? []).map((item) => ({
    label: stripEscapes(item.label),
    value: item.val,
  }));
  return { kind: "list", items };
}

function defaultValue(record: OptionRecord, chosen: ConfigControl): ConfigValue {
  switch (chosen.kind) {
    case "list": {
      const item = chosen.items[(record.defaultIndex ?? 1) - 1] ?? chosen.items[0];
      if (item === undefined) throw new Error(`config option ${record.var} has no items`);
      return item.value;
    }
    case "check":
      return record.defaultState ?? false;
    case "text":
      return record.defaultState ?? "";
    case "count":
    case "countAllowZero":
    case "integer":
    case "float":
      return record.defaultState ?? 0;
    default: {
      const unreachable: never = chosen;
      throw new Error(`unknown control ${String(unreachable)}`);
    }
  }
}

function option(record: OptionRecord): ConfigOption {
  const chosen = control(record);
  return {
    kind: "option",
    var: record.var,
    label: stripEscapes(record.label ?? ""),
    help: typeof record.tooltip === "string" ? stripEscapes(record.tooltip) : null,
    control: chosen,
    defaultValue: defaultValue(record, chosen),
    defaultPlaceholder: record.defaultPlaceholderState ?? null,
    gates: gates(record),
    legacy: record.legacy === true,
    hideIfInvalid: record.hideIfInvalid === true,
  };
}

function entry(record: unknown): ConfigSection["entries"][number] {
  if (typeof record === "object" && record !== null && "var" in record) {
    return option(OptionRecordSchema.parse(record));
  }
  const label = LabelRecordSchema.parse(record);
  return { kind: "label", text: stripEscapes(label.label), gates: gates(label) };
}

export function parseConfigOptions(text: string): readonly ConfigSection[] {
  const records = text
    .split("\n")
    .filter((line) => line.trim() !== "")
    .map((line): unknown => JSON.parse(line));
  const sections: { title: string; column: number; entries: ConfigSection["entries"][number][] }[] =
    [];
  for (const record of records) {
    const section = SectionRecordSchema.safeParse(record);
    const current = sections.at(-1);
    if (section.success || current === undefined) {
      const { section: title, col } = SectionRecordSchema.parse(record);
      sections.push({ title, column: col, entries: [] });
    } else {
      current.entries.push(entry(record));
    }
  }
  return ConfigSectionListSchema.parse(sections);
}
