import type { ClassInfo } from "../../engine/contract.ts";
import type { Sample } from "../import/samples.ts";
import type { PaletteItem } from "./search.ts";

export const COMMANDS: readonly PaletteItem[] = [
  {
    id: "new-build",
    group: "Commands",
    label: "New build",
    action: { kind: "navigate", to: "/new/class" },
  },
  {
    id: "import",
    group: "Commands",
    label: "Import build",
    action: { kind: "navigate", to: "/import" },
  },
  {
    id: "about",
    group: "Commands",
    label: "About theory-craft",
    action: { kind: "navigate", to: "/about" },
  },
];

export function exampleItems(samples: readonly Sample[]): PaletteItem[] {
  return samples.map((sample) => ({
    id: `example-${sample.id}`,
    group: "Examples",
    label: `Open example: ${sample.className}`,
    context: `Level ${String(sample.level)}`,
    action: { kind: "example", code: sample.code },
  }));
}

export function classItems(classes: readonly ClassInfo[]): PaletteItem[] {
  return classes.map((info) => ({
    id: `class-${String(info.id)}`,
    group: "Classes",
    label: `New ${info.name} build`,
    context: info.ascendancies.map((ascendancy) => ascendancy.name).join(", "),
    action: {
      kind: "navigate",
      to: `/new/ascendancy?class=${encodeURIComponent(info.name.toLowerCase())}`,
    },
  }));
}
