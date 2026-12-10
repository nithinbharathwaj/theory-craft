import type { NumericOutputKey, Output } from "../../engine/contract.ts";

export type StatColour =
  | "life"
  | "mana"
  | "es"
  | "spirit"
  | "str"
  | "dex"
  | "int"
  | "armour"
  | "evasion"
  | "fire"
  | "cold"
  | "lightning"
  | "chaos";

type Check = (value: number, output: Output) => boolean;

export interface StatRowDef {
  readonly kind: "stat";
  readonly stat: NumericOutputKey;
  readonly label: string;
  readonly fmt: string;
  readonly colour?: StatColour;
  readonly cond?: Check;
  readonly warn?: (value: number, output: Output) => string | undefined;
}

export interface ResistanceRowDef {
  readonly kind: "resistance";
  readonly stat: NumericOutputKey;
  readonly overCapStat: NumericOutputKey;
  readonly missingStat: NumericOutputKey;
  readonly label: string;
  readonly colour: StatColour;
  readonly immune?: (output: Output) => boolean;
}

export type RowDef = StatRowDef | ResistanceRowDef;

export interface StatGroup {
  readonly id: string;
  readonly title: string;
  readonly rows: readonly RowDef[];
}

const below = (key: NumericOutputKey): Check => {
  return (value, output) => value < (output[key] ?? 0);
};
const belowHundred: Check = (value) => value < 100;

function required(attribute: "Str" | "Dex" | "Int", name: string, colour: StatColour): StatRowDef {
  return {
    kind: "stat",
    stat: `Req${attribute}`,
    label: `${name} Required`,
    fmt: "d",
    colour,
    cond: (value, output) => value > (output[attribute] ?? 0),
    warn: () => `You do not meet the ${name} requirement.`,
  };
}

type Element = "Fire" | "Cold" | "Lightning" | "Chaos";

const ELEMENT_COLOUR: Readonly<Record<Element, StatColour>> = {
  Fire: "fire",
  Cold: "cold",
  Lightning: "lightning",
  Chaos: "chaos",
};

function resistance(element: Element): ResistanceRowDef {
  return {
    kind: "resistance",
    stat: `${element}Resist`,
    overCapStat: `${element}ResistOverCap`,
    missingStat: `Missing${element}Resist`,
    label: `${element} Resistance`,
    colour: ELEMENT_COLOUR[element],
  };
}

export const M1_STAT_GROUPS: readonly StatGroup[] = [
  {
    id: "attributes",
    title: "Attributes",
    rows: [
      { kind: "stat", stat: "Str", label: "Strength", fmt: "d", colour: "str" },
      required("Str", "Strength", "str"),
      { kind: "stat", stat: "Dex", label: "Dexterity", fmt: "d", colour: "dex" },
      required("Dex", "Dexterity", "dex"),
      { kind: "stat", stat: "Int", label: "Intelligence", fmt: "d", colour: "int" },
      required("Int", "Intelligence", "int"),
    ],
  },
  {
    id: "life-mana",
    title: "Life and mana",
    rows: [
      { kind: "stat", stat: "Life", label: "Total Life", fmt: "d", colour: "life" },
      {
        kind: "stat",
        stat: "LifeUnreserved",
        label: "Unreserved Life",
        fmt: "d",
        colour: "life",
        cond: below("Life"),
        warn: (value) => (value <= 0 ? "Your unreserved Life is below 1" : undefined),
      },
      {
        kind: "stat",
        stat: "LifeUnreservedPercent",
        label: "Unreserved Life",
        fmt: "d%%",
        colour: "life",
        cond: belowHundred,
      },
      { kind: "stat", stat: "Mana", label: "Total Mana", fmt: "d", colour: "mana" },
      {
        kind: "stat",
        stat: "ManaUnreserved",
        label: "Unreserved Mana",
        fmt: "d",
        colour: "mana",
        cond: below("Mana"),
        warn: (value) => (value < 0 ? "Your unreserved Mana is negative" : undefined),
      },
      {
        kind: "stat",
        stat: "ManaUnreservedPercent",
        label: "Unreserved Mana",
        fmt: "d%%",
        colour: "mana",
        cond: belowHundred,
      },
    ],
  },
  {
    id: "spirit",
    title: "Spirit",
    rows: [
      { kind: "stat", stat: "Spirit", label: "Total Spirit", fmt: "d", colour: "spirit" },
      {
        kind: "stat",
        stat: "SpiritUnreserved",
        label: "Unreserved Spirit",
        fmt: "d",
        colour: "spirit",
        cond: below("Spirit"),
        warn: (value) => (value < 0 ? "Your unreserved Spirit is negative" : undefined),
      },
      {
        kind: "stat",
        stat: "SpiritUnreservedPercent",
        label: "Unreserved Spirit",
        fmt: "d%%",
        colour: "spirit",
        cond: belowHundred,
      },
    ],
  },
  {
    id: "energy-shield",
    title: "Energy shield",
    rows: [{ kind: "stat", stat: "EnergyShield", label: "Energy Shield", fmt: "d", colour: "es" }],
  },
  {
    id: "defences",
    title: "Defences",
    rows: [
      { kind: "stat", stat: "Evasion", label: "Evasion rating", fmt: "d", colour: "evasion" },
      { kind: "stat", stat: "Armour", label: "Armour", fmt: "d", colour: "armour" },
    ],
  },
  {
    id: "resistances",
    title: "Resistances",
    rows: [
      resistance("Fire"),
      resistance("Cold"),
      resistance("Lightning"),
      { ...resistance("Chaos"), immune: (output: Output) => output.ChaosInoculation === true },
    ],
  },
];

/** Report whether a stat row is shown: the stat exists and passes its `cond`, or is non-zero when it has none. */
export function isShown(row: StatRowDef, output: Output): boolean {
  const value = output[row.stat];
  if (value === undefined) return false;
  return row.cond === undefined ? value !== 0 : row.cond(value, output);
}

/** Return the display label of an M1 stat, or of the resistance it is the cap or over-cap of. */
export function statLabel(key: NumericOutputKey): string | undefined {
  for (const row of M1_STAT_GROUPS.flatMap((group) => group.rows)) {
    if (row.stat === key) return row.label;
    if (row.kind === "resistance" && (row.overCapStat === key || row.missingStat === key)) {
      return row.label;
    }
  }
  return undefined;
}
