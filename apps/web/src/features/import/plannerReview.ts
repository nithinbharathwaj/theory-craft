import type { ClassInfo, PlannerImport } from "../../engine/contract.ts";
import { MECHANIC_MESSAGES } from "../../engine/mechanics.ts";
import { MAX_NAME } from "../new-build/flowState.ts";

type Disconnected = PlannerImport["warnings"]["disconnected"][number];
type NodeKind = NonNullable<Disconnected["kind"]>;

export type Tone = "warning" | "info" | "done";

export interface CountedId {
  readonly text: string;
  readonly count: number;
}

export interface DisconnectedNode extends Disconnected {
  readonly noteKept: boolean;
}

export type RowDetail =
  | { readonly kind: "ids"; readonly items: readonly CountedId[] }
  | { readonly kind: "nodes"; readonly items: readonly DisconnectedNode[] }
  | { readonly kind: "lines"; readonly items: readonly string[] };

export interface ReviewRow {
  readonly id: string;
  readonly tone: Tone;
  readonly text: string;
  readonly caption?: string;
  readonly detail?: RowDetail;
}

export interface Review {
  readonly verdict: "clean" | "partial" | "nothing";
  readonly verdictText: string;
  readonly verdictCaption?: string;
  readonly needsLook: readonly ReviewRow[];
  readonly cameIn: readonly ReviewRow[];
}

export const NODE_KIND_LABELS: Readonly<Record<NodeKind, string | undefined>> = {
  small: "Small",
  notable: "Notable",
  keystone: "Keystone",
  attribute: "Attribute",
  ascendancy: "Ascendancy",
  jewel_socket: "Jewel socket",
  class_start: undefined,
  ascendancy_start: undefined,
  image_only: undefined,
};

const DEFAULT_NAME = "Imported build";
const SHORT_FILE_NAME = 48;

function count(n: number, one: string, many: string): string {
  return `${n.toLocaleString("en-US")} ${n === 1 ? one : many}`;
}

function counted(ids: readonly string[]): CountedId[] {
  const counts = new Map<string, number>();
  for (const id of ids) counts.set(id, (counts.get(id) ?? 0) + 1);
  return Array.from(counts, ([text, n]) => ({ text, count: n }));
}

function cleanText(text: string): string {
  return Array.from(text, (c) => (/\p{Cc}/u.test(c) ? "" : c))
    .join("")
    .trim();
}

/**
 * Return the planner's name, else the file name without extension and ` [x.y]` suffix, else
 * "Imported build"; control characters are removed and the result is cut to `MAX_NAME`.
 */
export function defaultBuildName(name: string | null, fileName: string | null): string {
  const fromFile = (fileName ?? "")
    .replace(/\.(build|json|xml|txt)$/i, "")
    .replace(/\s*\[\d+\.\d+\]$/, "");
  const picked = [name ?? "", fromFile].map(cleanText).find((text) => text !== "");
  return Array.from(picked ?? DEFAULT_NAME)
    .slice(0, MAX_NAME)
    .join("")
    .trim();
}

/** Shorten a file name over 48 characters with `…`, keeping a short extension. */
export function shortFileName(fileName: string): string {
  if (fileName.length <= SHORT_FILE_NAME) return fileName;
  const dot = fileName.lastIndexOf(".");
  const extension = dot > 0 && fileName.length - dot <= 8 ? fileName.slice(dot) : "";
  return `${fileName.slice(0, SHORT_FILE_NAME - extension.length - 1)}…${extension}`;
}

function guessedClass(planner: PlannerImport, classes: readonly ClassInfo[]): ReviewRow[] {
  const { ascendancy } = planner.warnings;
  if (ascendancy === null) return [];
  const name = classes.find((c) => c.id === planner.class)?.name ?? "unknown";
  return ascendancy.kind === "unknown"
    ? [
        {
          id: "ascendancy",
          tone: "warning",
          text: `The file's ascendancy isn't one theory-craft knows, so the class was guessed from the passives: ${name}.`,
        },
      ]
    : [
        {
          id: "ascendancy",
          tone: "info",
          text: `The file doesn't name an ascendancy, so the class was guessed from the passives: ${name}.`,
        },
      ];
}

function warningRows(planner: PlannerImport, classes: readonly ClassInfo[]): ReviewRow[] {
  const { warnings } = planner;
  const rows: ReviewRow[] = [];
  const passives = counted(warnings.unknown_passives);
  if (passives.length > 0) {
    rows.push({
      id: "unknown-passives",
      tone: "warning",
      text: `${count(passives.length, "passive isn't", "passives aren't")} in this passive tree`,
      detail: { kind: "ids", items: passives },
    });
  }
  const gems = counted(warnings.unknown_gems);
  if (gems.length > 0) {
    rows.push({
      id: "unknown-gems",
      tone: "warning",
      text: `${count(gems.length, "gem isn't", "gems aren't")} recognised`,
      caption: "A skill whose main gem isn't recognised is left out with its supports.",
      detail: { kind: "ids", items: gems },
    });
  }
  const noted = new Set(planner.notes.map((note) => note.node_id));
  const nodes = warnings.disconnected.map((node) => ({
    ...node,
    noteKept: noted.has(node.node_id),
  }));
  if (nodes.length > 0) {
    rows.push({
      id: "disconnected",
      tone: "warning",
      text: `${count(nodes.length, "passive isn't", "passives aren't")} connected to the class start, so ${nodes.length === 1 ? "it wasn't" : "they weren't"} allocated`,
      ...(nodes.some((node) => node.noteKept) ? { caption: "Their notes are kept." } : {}),
      detail: { kind: "nodes", items: nodes },
    });
  }
  if (warnings.unsupported.length > 0) {
    rows.push({
      id: "unsupported",
      tone: "warning",
      text: "Some passives use tree rules theory-craft doesn't model yet, so which passives stay allocated may differ from Path of Building",
      detail: {
        kind: "lines",
        items: warnings.unsupported.map((id) => MECHANIC_MESSAGES.get(id) ?? id),
      },
    });
  }
  rows.push(...guessedClass(planner, classes));
  if (warnings.replaced_invalid_utf8) {
    rows.push({
      id: "utf8",
      tone: "info",
      text: "Some text in the file wasn't valid UTF-8. Unreadable characters were replaced with �.",
    });
  }
  return rows.toSorted((a, b) => Number(a.tone === "info") - Number(b.tone === "info"));
}

function cameInRows(planner: PlannerImport): ReviewRow[] {
  const allocated = planner.file_passives - planner.warnings.disconnected.length;
  const gems = planner.groups.reduce((sum, group) => sum + group.gems.length, 0);
  const groups = planner.groups.map(({ gems: [active, ...supports] }) => {
    const linked =
      supports.length === 0 ? "no supports" : count(supports.length, "support", "supports");
    return `${active?.name_spec ?? ""} · ${linked}`;
  });
  return [
    { id: "passives", tone: "done", text: `${count(allocated, "passive", "passives")} allocated` },
    {
      id: "groups",
      tone: "done",
      text: `${count(planner.groups.length, "skill group", "skill groups")}, ${count(gems, "gem", "gems")}`,
      ...(groups.length > 0 ? { detail: { kind: "lines", items: groups } } : {}),
    },
    {
      id: "notes",
      tone: "done",
      text: count(planner.notes.length, "passive note", "passive notes"),
    },
  ];
}

/** Build the review screen's verdict and rows from an import result. */
export function reviewPlanner(planner: PlannerImport, classes: readonly ClassInfo[]): Review {
  const needsLook = warningRows(planner, classes);
  const cameIn = cameInRows(planner);
  const allocated = planner.file_passives - planner.warnings.disconnected.length;
  if (allocated <= 0 && planner.groups.length === 0) {
    return {
      verdict: "nothing",
      verdictText: "Nothing in this file was recognised.",
      needsLook,
      cameIn,
    };
  }
  const warnings = needsLook.filter((row) => row.tone === "warning").length;
  if (warnings > 0) {
    return {
      verdict: "partial",
      verdictText: `Most of the file was matched. ${count(warnings, "thing", "things")} to check.`,
      needsLook,
      cameIn,
    };
  }
  return {
    verdict: "clean",
    verdictText: "Everything in the file was matched.",
    ...(needsLook.length > 0
      ? { verdictCaption: `See ${count(needsLook.length, "item", "items")} under Needs a look.` }
      : {}),
    needsLook,
    cameIn,
  };
}
