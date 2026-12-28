import type { NumericOutputKey, Output } from "../../engine/contract.ts";

export const STAT_COLOURS = [
  "life",
  "mana",
  "es",
  "spirit",
  "rage",
  "str",
  "dex",
  "int",
  "armour",
  "evasion",
  "physical",
  "fire",
  "cold",
  "lightning",
  "chaos",
] as const;

export type StatColour = (typeof STAT_COLOURS)[number];

export type SkillFlag =
  | "attack"
  | "attackPvP"
  | "brand"
  | "channelRelease"
  | "decayInteraction"
  | "hit"
  | "isPvP"
  | "monsterExplode"
  | "notAverage"
  | "notAveragePvP"
  | "removesDecay"
  | "showAverage"
  | "spell"
  | "warcry";

type NumberKey = {
  [K in keyof Output]-?: Output[K] extends number | undefined ? K : never;
}[keyof Output];
type FlagKey = Exclude<keyof Output, NumberKey>;

type Check = (value: number, output: Output) => boolean;
type Warn = (value: number, output: Output) => string | undefined;

export interface StatRowDef {
  readonly kind: "stat";
  readonly stat: NumericOutputKey;
  readonly label: string;
  readonly fmt: string;
  readonly scale?: "pc" | "mod";
  readonly colour?: StatColour;
  readonly flag?: SkillFlag;
  readonly cond?: Check;
  readonly warn?: Warn;
  readonly overCapStat?: NumericOutputKey;
  readonly zeroIsNegative?: true;
  readonly lowerIsBetter?: true;
  readonly compPercent?: true;
  readonly hidden?: true;
  readonly child?: true;
}

export interface ResistanceRowDef {
  readonly kind: "resistance";
  readonly stat: NumericOutputKey;
  readonly overCapStat: NumericOutputKey;
  readonly missingStat: NumericOutputKey;
  readonly label: string;
  readonly colour: StatColour;
  readonly immune?: (output: Output) => boolean;
  readonly cond?: Check;
}

export type RowDef = StatRowDef | ResistanceRowDef;

export interface StatGroup {
  readonly id: string;
  readonly title: string;
  readonly rows: readonly RowDef[];
}

export const DOT_DPS_CAP = 35791394;

type RowOptions = Omit<StatRowDef, "kind" | "stat" | "label" | "fmt">;

function row(
  stat: NumericOutputKey,
  label: string,
  fmt: string,
  options: RowOptions = {},
): StatRowDef {
  return { kind: "stat", stat, label, fmt, ...options };
}

function tint(colour: StatColour | undefined): RowOptions {
  return colour === undefined ? {} : { colour };
}

const always: Check = () => true;
const positive: Check = (value) => value > 0;
const belowHundred: Check = (value) => value < 100;
const below = (key: NumberKey): Check => {
  return (value, output) => value < (output[key] ?? 0);
};
const flagged = (key: FlagKey): Check => {
  return (_, output) => output[key] === true;
};
const untriggered: Check = (_, output) => output.TriggerTime === undefined;
const triggered: Check = (_, output) => (output.TriggerTime ?? 0) !== 0;

function zero(output: Output, keys: readonly NumberKey[]): boolean {
  return keys.every((key) => (output[key] ?? 0) === 0);
}

function beyondHits(...others: readonly NumberKey[]): Check {
  return (value, output) => value !== output.TotalDPS && zero(output, others);
}

function dotCapped(message: string): Warn {
  return (value) => (value >= DOT_DPS_CAP ? message : undefined);
}

function recovery(
  stat: NumericOutputKey,
  total: NumberKey,
  [regen, recovered]: readonly [string, string],
  colour?: StatColour,
): StatRowDef[] {
  return [
    row(stat, regen, ".1f", {
      ...tint(colour),
      cond: (value, output) => (output[total] ?? 0) <= 0 && value !== 0,
    }),
    row(stat, recovered, ".1f", {
      ...tint(colour),
      cond: (value, output) => (output[total] ?? 0) > 0 && value !== 0,
    }),
  ];
}

function cost(
  stat: NumericOutputKey,
  label: string,
  fmt: string,
  hasCost: FlagKey,
  colour?: StatColour,
): StatRowDef {
  return row(stat, label, fmt, {
    ...tint(colour),
    cond: flagged(hasCost),
    compPercent: true,
    lowerIsBetter: true,
  });
}

function required(attribute: "Str" | "Dex" | "Int", name: string, colour: StatColour): StatRowDef {
  return row(`Req${attribute}`, `${name} Required`, "d", {
    colour,
    lowerIsBetter: true,
    cond: (value, output) => value > (output[attribute] ?? 0),
    warn: () => `You do not meet the ${name} requirement.`,
  });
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
    cond: always,
  };
}

function overMax(element: Element): StatRowDef {
  return row(`${element}ResistOverCap`, `${element} Res. Over Max`, "d%%", { hidden: true });
}

const castRate: Check = (value, output) =>
  value > 0 && output.ChannelTime === undefined && (output.TriggerTime ?? 0) === 0;

const totalDot: Check = (value, output) =>
  output.showTotalDotDPS === true ||
  (value !== output.TotalDot &&
    value !== output.TotalPoisonDPS &&
    value !== output.CausticGroundDPS &&
    value !== (output.TotalIgniteDPS ?? output.IgniteDPS) &&
    value !== output.BurningGroundDPS &&
    value !== output.BleedDPS &&
    value !== output.CorruptingBloodDPS);

const combinedDps: Check = (value, output) =>
  value !== (output.TotalDPS ?? 0) + (output.TotalDot ?? 0) &&
  value !== output.WithImpaleDPS &&
  (output.showTotalDotDPS === true ||
    (value !== output.WithPoisonDPS &&
      value !== output.WithIgniteDPS &&
      value !== output.WithBleedDPS));

const combinedAverage: Check = (value, output) =>
  value !== output.AverageDamage &&
  zero(output, ["TotalDot"]) &&
  (value !== output.WithPoisonDPS ||
    value !== output.WithIgniteDPS ||
    value !== output.WithBleedDPS);

const elementalMaxHitsEqual = (output: Output): boolean =>
  output.LightningMaximumHitTaken === output.ColdMaximumHitTaken &&
  output.LightningMaximumHitTaken === output.FireMaximumHitTaken;

const OFFENCE: readonly StatRowDef[] = [
  row("ActiveMinionLimit", "Active Minion Limit", "d"),
  row("AverageHit", "Average Hit", ".1f", { compPercent: true }),
  row("PvpAverageHit", "PvP Average Hit", ".1f", { compPercent: true, flag: "isPvP" }),
  row("AverageDamage", "Average Damage", ".1f", { compPercent: true, flag: "attack" }),
  row("AverageDamage", "Average Damage", ".1f", {
    compPercent: true,
    flag: "monsterExplode",
    cond: (_, output) => output.HitChance !== 100,
  }),
  row("AverageBurstDamage", "Average Burst Damage", ".1f", {
    compPercent: true,
    cond: (value, output) => (output.AverageBurstHits ?? 0) > 1 && value > 0,
  }),
  row("PvpAverageDamage", "PvP Average Damage", ".1f", { compPercent: true, flag: "attackPvP" }),
  row("Speed", "Attack Rate", ".2f", { compPercent: true, flag: "attack", cond: castRate }),
  row("Speed", "Cast Rate", ".2f", { compPercent: true, flag: "spell", cond: castRate }),
  row("Speed", "Effective Trigger Rate", ".2f", { compPercent: true, cond: triggered }),
  row("WarcryCastTime", "Cast Time", ".2fs", {
    lowerIsBetter: true,
    compPercent: true,
    flag: "warcry",
  }),
  row("ChannelTime", "Channel Time", ".2fs", {
    lowerIsBetter: true,
    compPercent: true,
    flag: "channelRelease",
    cond: untriggered,
  }),
  row("HitSpeed", "Hit Rate", ".2f", { compPercent: true, cond: untriggered }),
  row("ChannelTimeToTrigger", "Channel Time", ".2fs", { lowerIsBetter: true, compPercent: true }),
  row("TrapThrowingTime", "Trap Throwing Time", ".2fs", { lowerIsBetter: true, compPercent: true }),
  row("TrapCooldown", "Trap Cooldown", ".3fs", { lowerIsBetter: true }),
  row("MineLayingTime", "Mine Throwing Time", ".2fs", { lowerIsBetter: true, compPercent: true }),
  row("TrapThrowCount", "Avg. Traps per Throw", ".2f"),
  row("MineThrowCount", "Avg. Mines per Throw", ".2f"),
  row("TotemPlacementTime", "Totem Placement Time", ".2fs", {
    lowerIsBetter: true,
    compPercent: true,
    cond: untriggered,
  }),
  row("FiringRate", "Firing Rate", ".2f", { compPercent: true, cond: always }),
  row("ReloadTime", "Reload Time", ".2fs", {
    lowerIsBetter: true,
    compPercent: true,
    cond: always,
  }),
  row("PreEffectiveCritChance", "Crit Chance", ".2f%%", { flag: "hit" }),
  row("CritChance", "Effective Crit Chance", ".2f%%", {
    flag: "hit",
    cond: (value, output) => value !== output.PreEffectiveCritChance,
  }),
  row("CritBifurcates", "Crit Bifurcate Chance", ".2f%%", {
    flag: "hit",
    cond: (_, output) => (output.CritForks ?? 0) > 0,
  }),
  row("CritMultiplier", "Crit Multiplier", "d%%", {
    scale: "pc",
    cond: (_, output) => (output.CritChance ?? 0) > 0,
  }),
  row("HitChance", "Hit Chance", ".0f%%", { flag: "attack" }),
  row("HitChance", "Hit Chance", ".0f%%", { cond: flagged("enemyHasSpellBlock") }),
  row("AccuracyHitChanceUncapped", "Uncap. Hit Chance", ".0f%%", {
    flag: "attack",
    cond: (value) => value > 100,
  }),
  row("TotalDPS", "Hit DPS", ".1f", { compPercent: true, flag: "notAverage" }),
  row("PvpTotalDPS", "PvP Hit DPS", ".1f", { compPercent: true, flag: "notAveragePvP" }),
  row("TotalDPS", "Hit DPS", ".1f", { compPercent: true, flag: "showAverage", cond: triggered }),
  row("TotalDot", "DoT DPS", ".1f", { compPercent: true }),
  row("WithDotDPS", "Total DPS inc. DoT", ".1f", {
    compPercent: true,
    flag: "notAverage",
    cond: beyondHits("PoisonDPS", "IgniteDPS", "ImpaleDPS", "BleedDPS"),
  }),
  row("BleedDPS", "Bleed DPS", ".1f", {
    compPercent: true,
    warn: dotCapped("Bleed DPS exceeds in game limit"),
  }),
  row("CorruptingBloodDPS", "Corrupting Blood DPS", ".1f", {
    compPercent: true,
    warn: dotCapped("Corrupting Blood DPS exceeds in game limit"),
  }),
  row("BleedDamage", "Total Damage per Bleed", ".1f", { compPercent: true, flag: "showAverage" }),
  row("WithBleedDPS", "Total DPS inc. Bleed", ".1f", {
    compPercent: true,
    flag: "notAverage",
    cond: beyondHits("TotalDot", "PoisonDPS", "ImpaleDPS", "IgniteDPS"),
  }),
  row("IgniteDPS", "Ignite DPS", ".1f", {
    compPercent: true,
    warn: dotCapped("Ignite DPS exceeds in game limit"),
  }),
  row("IgniteDamage", "Total Damage per Ignite", ".1f", { compPercent: true, flag: "showAverage" }),
  row("BurningGroundDPS", "Burning Ground DPS", ".1f", {
    compPercent: true,
    warn: dotCapped("Burning Ground DPS exceeds in game limit"),
  }),
  row("WithIgniteDPS", "Total DPS inc. Ignite", ".1f", {
    compPercent: true,
    flag: "notAverage",
    cond: beyondHits("TotalDot", "PoisonDPS", "ImpaleDPS", "BleedDPS"),
  }),
  row("PoisonDPS", "Poison DPS", ".1f", {
    compPercent: true,
    warn: dotCapped("Poison DPS exceeds in game limit"),
  }),
  row("CausticGroundDPS", "Caustic Ground DPS", ".1f", {
    compPercent: true,
    warn: dotCapped("Caustic Ground DPS exceeds in game limit"),
  }),
  row("PoisonDamage", "Total Damage per Poison", ".1f", { compPercent: true, flag: "showAverage" }),
  row("WithPoisonDPS", "Total DPS inc. Poison", ".1f", {
    compPercent: true,
    flag: "notAverage",
    cond: beyondHits("TotalDot", "IgniteDPS", "ImpaleDPS", "BleedDPS"),
  }),
  row("DecayDPS", "Decay DPS", ".1f", { compPercent: true }),
  row("DecayInflictedTotal", "Decay Inflicted/s", ".1f", {
    compPercent: true,
    flag: "decayInteraction",
    cond: positive,
  }),
  row("DecayUptimeRatio", "Decay Uptime", "d%%", { flag: "removesDecay" }),
  row("TotalDotDPS", "Total DoT DPS", ".1f", {
    compPercent: true,
    cond: totalDot,
    warn: dotCapped("DoT DPS exceeds in game limit"),
  }),
  row("ImpaleDPS", "Impale Damage", ".1f", { compPercent: true, flag: "showAverage" }),
  row("WithImpaleDPS", "Damage inc. Impale", ".1f", {
    compPercent: true,
    flag: "showAverage",
    cond: beyondHits("TotalDot", "IgniteDPS", "PoisonDPS", "BleedDPS"),
  }),
  row("ImpaleDPS", "Impale DPS", ".1f", { compPercent: true, flag: "notAverage" }),
  row("WithImpaleDPS", "Total DPS inc. Impale", ".1f", {
    compPercent: true,
    flag: "notAverage",
    cond: beyondHits("TotalDot", "IgniteDPS", "PoisonDPS", "BleedDPS"),
  }),
  row("CullingDPS", "Culling DPS", ".1f", { compPercent: true, cond: positive }),
  row("ReservationDPS", "Reservation DPS", ".1f", { compPercent: true, cond: positive }),
  row("CombinedDPS", "Combined DPS", ".1f", {
    compPercent: true,
    flag: "notAverage",
    cond: combinedDps,
  }),
  row("CombinedAvg", "Combined Total Damage", ".1f", {
    compPercent: true,
    flag: "showAverage",
    cond: combinedAverage,
  }),
  row("ExplodeChance", "Total Explode Chance", ".0f%%"),
  row("CombinedAvgToMonsterLife", "Enemy Life Equivalent", ".1f%%"),
  row("Cooldown", "Skill Cooldown", ".3fs", { lowerIsBetter: true }),
  row("SealCooldown", "Seal Gain Frequency", ".2fs", { lowerIsBetter: true }),
  row("SealMax", "Max Number of Seals", "d"),
  row("TimeMaxSeals", "Time to Gain Max Seals", ".2fs", { lowerIsBetter: true }),
  row("AreaOfEffectRadiusMetres", "AoE Radius", ".1fm"),
  row("BrandAttachmentRangeMetre", "Attachment Range", ".1fm", { flag: "brand" }),
  row("BrandTicks", "Activations per Brand", "d", { flag: "brand" }),
  cost("ManaCost", "Mana Cost", "d", "ManaHasCost", "mana"),
  cost("ManaPercentCost", "Mana Cost", "d%%", "ManaPercentHasCost", "mana"),
  cost("ManaPerSecondCost", "Mana Cost per second", ".2f", "ManaPerSecondHasCost", "mana"),
  cost(
    "ManaPercentPerSecondCost",
    "Mana Cost per second",
    ".2f%%",
    "ManaPercentPerSecondHasCost",
    "mana",
  ),
  cost("LifeCost", "Life Cost", "d", "LifeHasCost", "life"),
  cost("LifePercentCost", "Life Cost", "d%%", "LifePercentHasCost", "life"),
  cost("LifePerSecondCost", "Life Cost per second", ".2f", "LifePerSecondHasCost", "life"),
  cost(
    "LifePercentPerSecondCost",
    "Life Cost per second",
    ".2f%%",
    "LifePercentPerSecondHasCost",
    "life",
  ),
  cost("ESCost", "Energy Shield Cost", "d", "ESHasCost", "es"),
  cost("ESPerSecondCost", "ES Cost per second", ".2f", "ESPerSecondHasCost", "es"),
  cost("ESPercentPerSecondCost", "ES Cost per second", ".2f%%", "ESPercentPerSecondHasCost", "es"),
  cost("WardCost", "Runic Ward Cost", "d", "WardHasCost"),
  cost("WardPercentCost", "Runic Ward Cost", "d%%", "WardPercentHasCost"),
  cost("WardPerSecondCost", "Runic Ward Cost / s", ".2f", "WardPerSecondHasCost"),
  cost("RageCost", "Rage Cost", "d", "RageHasCost", "rage"),
  cost("RagePerSecondCost", "Rage Cost per second", ".2f", "RagePerSecondHasCost", "rage"),
  cost("SoulCost", "Soul Cost", "d", "SoulHasCost", "rage"),
];

const lowAccuracy: Warn = (value, output) =>
  value < (output.Life ?? 0) ? "You do not have enough Accuracy for Precise Technique" : undefined;

const EVADE_CHANCES = [
  ["MeleeEvadeChance", "Melee Evade Chance"],
  ["ProjectileEvadeChance", "Projectile Evade Chance"],
  ["SpellEvadeChance", "Spell Evade Chance"],
  ["SpellProjectileEvadeChance", "Spell Proj. Evade Chance"],
] as const;

const SPLIT_MAX_HITS = [
  ["FireMaximumHitTaken", "Fire Max Hit", "fire"],
  ["ColdMaximumHitTaken", "Cold Max Hit", "cold"],
  ["LightningMaximumHitTaken", "Lightning Max Hit", "lightning"],
] as const;

export const STAT_GROUPS: readonly StatGroup[] = [
  { id: "offence", title: "Offence", rows: OFFENCE },
  {
    id: "attributes",
    title: "Attributes",
    rows: [
      row("Str", "Strength", "d", { colour: "str" }),
      required("Str", "Strength", "str"),
      row("Dex", "Dexterity", "d", { colour: "dex" }),
      required("Dex", "Dexterity", "dex"),
      row("Int", "Intelligence", "d", { colour: "int" }),
      required("Int", "Intelligence", "int"),
      row("Devotion", "Devotion", "d"),
      row("Tribute", "Tribute", "d"),
    ],
  },
  {
    id: "hit-pool",
    title: "Hit pool",
    rows: [
      row("TotalEHP", "Effective Hit Pool", ".0f", { compPercent: true }),
      row("PvPTotalTakenHit", "PvP Hit Taken", ".1f", { lowerIsBetter: true, flag: "isPvP" }),
      row("PhysicalMaximumHitTaken", "Phys Max Hit", ".0f", {
        compPercent: true,
        colour: "physical",
      }),
      row("LightningMaximumHitTaken", "Elemental Max Hit", ".0f", {
        compPercent: true,
        colour: "lightning",
        cond: (_, output) => elementalMaxHitsEqual(output),
      }),
      ...SPLIT_MAX_HITS.map(([stat, label, colour]) =>
        row(stat, label, ".0f", {
          colour,
          compPercent: true,
          cond: (_, output) => !elementalMaxHitsEqual(output),
        }),
      ),
      row("ChaosMaximumHitTaken", "Chaos Max Hit", ".0f", { compPercent: true, colour: "chaos" }),
    ],
  },
  {
    id: "accuracy",
    title: "Accuracy",
    rows: [
      row("MainHandAccuracy", "MH Accuracy", "d", {
        child: true,
        cond: flagged("PreciseTechnique"),
        warn: lowAccuracy,
      }),
      row("OffHandAccuracy", "OH Accuracy", "d", {
        child: true,
        cond: flagged("PreciseTechnique"),
        warn: lowAccuracy,
      }),
    ],
  },
  {
    id: "nightguard",
    title: "Nightguard",
    rows: [
      row("Nightguard", "Total Nightguard", "d", { colour: "chaos" }),
      row("ReservedNightguard", "Reserved Nightguard", "d", { colour: "chaos" }),
    ],
  },
  {
    id: "spirit",
    title: "Spirit",
    rows: [
      row("Spirit", "Total Spirit", "d", { compPercent: true, colour: "spirit" }),
      row("SpiritUnreserved", "Unreserved Spirit", "d", {
        compPercent: true,
        colour: "spirit",
        cond: below("Spirit"),
        warn: (value) => (value < 0 ? "Your unreserved Spirit is negative" : undefined),
      }),
      row("SpiritUnreservedPercent", "Unreserved Spirit", "d%%", {
        colour: "spirit",
        cond: belowHundred,
      }),
    ],
  },
  {
    id: "life-mana",
    title: "Life and mana",
    rows: [
      row("Life", "Total Life", "d", { compPercent: true, colour: "life" }),
      row("Spec:LifeInc", "%Inc Life", "d%%", {
        colour: "life",
        cond: (value, output) => value > 0 && (output.Life ?? 0) > 1,
      }),
      row("LifeUnreserved", "Unreserved Life", "d", {
        compPercent: true,
        colour: "life",
        cond: below("Life"),
        warn: (value) => (value <= 0 ? "Your unreserved Life is below 1" : undefined),
        zeroIsNegative: true,
      }),
      row("LifeRecoverable", "Life Recoverable", "d", {
        colour: "life",
        cond: below("LifeUnreserved"),
      }),
      row("LifeUnreservedPercent", "Unreserved Life", "d%%", {
        colour: "life",
        cond: belowHundred,
        zeroIsNegative: true,
      }),
      ...recovery("LifeRegenRecovery", "LifeRecovery", ["Life Regen", "Life Recovery"], "life"),
      row("LifeLeechGainRate", "Life Leech/On Hit Rate", ".1f", {
        compPercent: true,
        colour: "life",
      }),
      row("LifeLeechGainPerHit", "Life Leech/Gain per Hit", ".1f", {
        compPercent: true,
        colour: "life",
      }),
      row("Mana", "Total Mana", "d", { compPercent: true, colour: "mana" }),
      row("Spec:ManaInc", "%Inc Mana from Tree", "d%%", { colour: "mana" }),
      row("ManaUnreserved", "Unreserved Mana", "d", {
        compPercent: true,
        colour: "mana",
        cond: below("Mana"),
        warn: (value) => (value < 0 ? "Your unreserved Mana is negative" : undefined),
      }),
      row("ManaUnreservedPercent", "Unreserved Mana", "d%%", {
        colour: "mana",
        cond: belowHundred,
      }),
      ...recovery("ManaRegenRecovery", "ManaRecovery", ["Mana Regen", "Mana Recovery"], "mana"),
      row("ManaLeechGainRate", "Mana Leech/On Hit Rate", ".1f", {
        compPercent: true,
        colour: "mana",
      }),
      row("ManaLeechGainPerHit", "Mana Leech/Gain per Hit", ".1f", {
        compPercent: true,
        colour: "mana",
      }),
    ],
  },
  {
    id: "energy-shield",
    title: "Energy shield",
    rows: [
      row("EnergyShield", "Energy Shield", "d", { compPercent: true, colour: "es" }),
      row("EnergyShieldRecoveryCap", "Recoverable ES", "d", {
        colour: "es",
        cond: flagged("CappingES"),
      }),
      row("Spec:EnergyShieldInc", "%Inc ES from Tree", "d%%", { colour: "es" }),
      ...recovery(
        "EnergyShieldRegenRecovery",
        "EnergyShieldRecovery",
        ["ES Regen", "ES Recovery"],
        "es",
      ),
      row("EnergyShieldLeechGainRate", "ES Leech/On Hit Rate", ".1f", {
        compPercent: true,
        colour: "es",
      }),
      row("EnergyShieldLeechGainPerHit", "ES Leech/Gain per Hit", ".1f", {
        compPercent: true,
        colour: "es",
      }),
      row("Ward", "Runic Ward", "d", { compPercent: true }),
      ...recovery("WardRegenRecovery", "WardRecovery", ["Runic Ward Regen", "Runic Ward Recovery"]),
      row("sharedGuardAbsorb", "Guard", "d", { compPercent: true }),
    ],
  },
  {
    id: "rage",
    title: "Rage",
    rows: [
      row("Rage", "Rage", "d", { compPercent: true, colour: "rage" }),
      row("RageRegenRecovery", "Rage Regen", ".1f", { compPercent: true, colour: "rage" }),
    ],
  },
  {
    id: "recovery",
    title: "Recovery",
    rows: [
      row("TotalBuildDegen", "Total Degen", ".1f", { lowerIsBetter: true }),
      row("TotalNetRegen", "Total Net Recovery", "+.1f"),
      row("NetLifeRegen", "Net Life Recovery", "+.1f", { colour: "life" }),
      row("NetManaRegen", "Net Mana Recovery", "+.1f", { colour: "mana" }),
      row("NetWardRegen", "Net Runic Ward Recovery", "+.1f"),
      row("NetEnergyShieldRegen", "Net ES Recovery", "+.1f", { colour: "es" }),
    ],
  },
  {
    id: "defences",
    title: "Defences",
    rows: [
      row("Evasion", "Evasion rating", "d", { compPercent: true, colour: "evasion" }),
      row("Spec:EvasionInc", "%Inc Evasion from Tree", "d%%", { colour: "evasion" }),
      row("EvadeChance", "Evade Chance", "d%%", {
        colour: "evasion",
        cond: (value, output) => value > 0 && output.noSplitEvade === true,
      }),
      ...EVADE_CHANCES.map(([stat, label]) =>
        row(stat, label, "d%%", {
          colour: "evasion",
          cond: (value, output) => value > 0 && output.splitEvade === true,
        }),
      ),
      row("DeflectionRating", "Deflection Rating", "d", { compPercent: true, colour: "evasion" }),
      row("DeflectChance", "Deflect Chance", "d%%", { compPercent: true, colour: "evasion" }),
      row("Armour", "Armour", "d", { compPercent: true, colour: "armour" }),
      row("Spec:ArmourInc", "%Inc Armour from Tree", "d%%"),
      row("PhysicalDamageReduction", "Phys. Damage Reduction", "d%%", { cond: always }),
      row("EffectiveBlockChance", "Block Chance", ".3f%%", { overCapStat: "BlockChanceOverCap" }),
      row("EffectiveSpellBlockChance", "Spell Block Chance", ".3f%%", {
        overCapStat: "SpellBlockChanceOverCap",
      }),
      row("AttackDodgeChance", "Attack Dodge Chance", "d%%", {
        overCapStat: "AttackDodgeChanceOverCap",
      }),
      row("SpellDodgeChance", "Spell Dodge Chance", "d%%", {
        overCapStat: "SpellDodgeChanceOverCap",
      }),
      row("EffectiveSpellSuppressionChance", "Spell Suppression Chance", ".2f%%", {
        overCapStat: "SpellSuppressionChanceOverCap",
      }),
    ],
  },
  {
    id: "resistances",
    title: "Resistances",
    rows: [
      resistance("Fire"),
      overMax("Fire"),
      resistance("Cold"),
      overMax("Cold"),
      resistance("Lightning"),
      overMax("Lightning"),
      {
        ...resistance("Chaos"),
        immune: (output: Output) => output.ChaosInoculation === true,
        cond: (_, output) => output.ChaosInoculation !== true,
      },
      overMax("Chaos"),
    ],
  },
  {
    id: "other",
    title: "Other",
    rows: [
      row("EffectiveMovementSpeedMod", "Movement Speed Modifier", "+.1f%%", {
        scale: "mod",
        cond: always,
      }),
      row("MovementSpeedWhileUsingSkill", "Skill Movement Speed", "+.1f%%", {
        scale: "mod",
        cond: always,
      }),
      row("PresenceRadiusMetres", "Presence Radius", ".1fm", { compPercent: true }),
      row("FullDPS", "Full DPS", ".1f", { compPercent: true }),
      row("FullDotDPS", "Full Dot DPS", ".1f", {
        compPercent: true,
        cond: (value) => value >= DOT_DPS_CAP,
        warn: () => "Full Dot DPS exceeds in game limit",
      }),
    ],
  },
];

function passes(def: StatRowDef, value: number, output: Output): boolean {
  return def.flag === undefined && (def.cond === undefined || def.cond(value, output));
}

/** Report whether a stat row is shown: the stat exists and passes its `cond`, or is non-zero when it has none. */
export function isShown(def: StatRowDef, output: Output): boolean {
  const value = output[def.stat];
  if (value === undefined || def.hidden === true) return false;
  return passes(def, value, output) && (def.cond !== undefined || value !== 0);
}

export function rowWarning(def: StatRowDef, output: Output): string | undefined {
  const value = output[def.stat];
  if (value === undefined || def.warn === undefined || !passes(def, value, output)) {
    return undefined;
  }
  return def.warn(value, output);
}

export function collectWarnings(groups: readonly StatGroup[], output: Output): string[] {
  const warnings = groups.flatMap((group) =>
    group.rows.flatMap((def) => (def.kind === "stat" ? (rowWarning(def, output) ?? []) : [])),
  );
  return [...new Set(warnings)];
}

/** Return the display label of a stat, or of the row it is the cap or over-cap of. */
export function statLabel(key: NumericOutputKey): string | undefined {
  for (const def of STAT_GROUPS.flatMap((group) => group.rows)) {
    if (def.stat === key || def.overCapStat === key) return def.label;
    if (def.kind === "resistance" && def.missingStat === key) return def.label;
  }
  return undefined;
}
