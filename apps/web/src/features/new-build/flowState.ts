import type { AscendancyInfo, ClassInfo } from "../../engine/contract.ts";

export const MAX_NAME = 80;

export function slug(name: string): string {
  return name
    .toLowerCase()
    .replace(/\s+/g, "-")
    .replace(/[^a-z0-9-]/g, "");
}

export function parseLevel(text: string): number | undefined {
  const trimmed = text.trim();
  if (!/^\d+$/.test(trimmed)) return undefined;
  const level = Number(trimmed);
  return level >= 1 && level <= 100 ? level : undefined;
}

export function cleanName(text: string, fallback: string): string {
  const cleaned = Array.from(text, (c) => (/\p{Cc}/u.test(c) ? "" : c))
    .join("")
    .trim();
  return cleaned === "" ? fallback : cleaned;
}

export function defaultName(cls: ClassInfo, ascendancy: AscendancyInfo | null): string {
  return `${ascendancy?.name ?? cls.name} build`;
}

export function findClass(
  classes: readonly ClassInfo[],
  classSlug: string | null,
): ClassInfo | undefined {
  return classes.find((c) => slug(c.name) === classSlug);
}

export type AscendancyChoice = AscendancyInfo | "later";

export function findAscendancy(
  cls: ClassInfo,
  ascendancySlug: string | null,
): AscendancyChoice | undefined {
  if (ascendancySlug === "later") return "later";
  return cls.ascendancies.find((a) => slug(a.name) === ascendancySlug);
}

const ATTRIBUTES = [
  ["str", "Str", "Strength"],
  ["dex", "Dex", "Dexterity"],
  ["int", "Int", "Intelligence"],
] as const;

export interface AttributeLine {
  readonly focus: string;
  readonly parts: readonly {
    readonly short: string;
    readonly value: number;
    readonly top: boolean;
  }[];
  readonly spoken: string;
}

export function attributeLine(cls: ClassInfo): AttributeLine {
  const top = Math.max(cls.base.str, cls.base.dex, cls.base.int);
  const parts = ATTRIBUTES.map(([key, short, long]) => ({
    short,
    long,
    value: cls.base[key],
    top: cls.base[key] === top,
  }));
  return {
    focus: parts
      .filter((p) => p.top)
      .map((p) => p.long)
      .join(" and "),
    parts,
    spoken: parts.map((p) => `${p.long} ${String(p.value)}`).join(", "),
  };
}
