import { describe, expect, it } from "vitest";

import type { Output } from "../../engine/contract.ts";
import {
  DOT_DPS_CAP,
  STAT_COLOURS,
  STAT_GROUPS,
  type StatRowDef,
  collectWarnings,
  statLabel,
} from "./displayStats.ts";
import { shownStat } from "./statValues.ts";
import css from "./StatsSidebar.module.css?raw";

const STAT_ROWS: readonly StatRowDef[] = STAT_GROUPS.flatMap((group) =>
  group.rows.filter((row) => row.kind === "stat"),
);

function shown(output: Output): [string, string][] {
  return STAT_ROWS.flatMap((def) => {
    const row = shownStat(def, output);
    if (row === undefined) return [];
    return [[def.label, `${row.value}${row.overCap === undefined ? "" : ` ${row.overCap}`}`]];
  });
}

describe("STAT_GROUPS rows format like PoB's displayStats", () => {
  it.each<[string, Output, [string, string][]]>([
    [
      "d%% with pc scales a fraction",
      { CritMultiplier: 1.5, CritChance: 5 },
      [["Crit Multiplier", "150%"]],
    ],
    [
      ".3f%% shows block chance with its over-cap figure",
      { EffectiveBlockChance: 50.12345, BlockChanceOverCap: 7.9 },
      [["Block Chance", "50.123% (+7%)"]],
    ],
    [
      ".0f%% rounds a hit chance",
      { HitChance: 87.6, enemyHasSpellBlock: true },
      [["Hit Chance", "88%"]],
    ],
    [
      ".3fs keeps three decimals of seconds",
      { Cooldown: 1.25 },
      [["Skill Cooldown", "1.250\u2009s"]],
    ],
    [
      ".1fm puts a thin space before metres",
      { PresenceRadiusMetres: 4 },
      [["Presence Radius", "4.0\u2009m"]],
    ],
    ["+.1f signs a net recovery", { NetLifeRegen: 12.34 }, [["Net Life Recovery", "+12.3"]]],
    [
      "mod shows the change from 100%",
      { EffectiveMovementSpeedMod: 0.9 },
      [["Movement Speed Modifier", "−10.0%"]],
    ],
    [".1f groups a large DPS", { FullDPS: 1234567.89 }, [["Full DPS", "1,234,567.9"]]],
    [".0f groups a hit pool", { TotalEHP: 12345.5 }, [["Effective Hit Pool", "12,346"]]],
  ])("%s", (_, output, expected) => {
    expect(shown(output)).toEqual(expected);
  });
});

describe("STAT_GROUPS", () => {
  it("follows the order of PoB's displayStats separators", () => {
    expect(STAT_GROUPS.map((group) => group.id)).toEqual([
      "offence",
      "attributes",
      "hit-pool",
      "accuracy",
      "nightguard",
      "spirit",
      "life-mana",
      "energy-shield",
      "rage",
      "recovery",
      "defences",
      "resistances",
      "other",
    ]);
  });
});

describe("STAT_GROUPS row conditions", () => {
  it.each<[string, Output, [string, string][]]>([
    [
      "hand accuracy needs Precise Technique",
      { MainHandAccuracy: 900, OffHandAccuracy: 800, Life: 1000, PreciseTechnique: true },
      [
        ["MH Accuracy", "900"],
        ["OH Accuracy", "800"],
        ["Total Life", "1,000"],
      ],
    ],
    ["hand accuracy is hidden without Precise Technique", { MainHandAccuracy: 900 }, []],
    [
      "a row without a condition is hidden at zero",
      { Devotion: 0, Tribute: 3 },
      [["Tribute", "3"]],
    ],
    [
      "an always-shown row is shown at zero",
      { PhysicalDamageReduction: 0 },
      [["Phys. Damage Reduction", "0%"]],
    ],
    [
      "a row needing a main skill flag stays hidden",
      { AverageDamage: 100, PreEffectiveCritChance: 5 },
      [],
    ],
    [
      "a cost row needs its has-cost flag",
      { ManaCost: 12, LifeCost: 30, LifeHasCost: true, ManaHasCost: false },
      [["Life Cost", "30"]],
    ],
    ["recoverable ES needs CappingES", { EnergyShieldRecoveryCap: 200, CappingES: false }, []],
    [
      "regeneration without recovery is labelled Regen",
      { LifeRegenRecovery: 12.5, LifeRecovery: 0 },
      [["Life Regen", "12.5"]],
    ],
    [
      "regeneration with recovery is labelled Recovery",
      { LifeRegenRecovery: 12.5, LifeRecovery: 3 },
      [["Life Recovery", "12.5"]],
    ],
    ["a zero regeneration is hidden", { ManaRegenRecovery: 0, ManaRecovery: 5 }, []],
    [
      "equal elemental max hits share one row",
      { FireMaximumHitTaken: 900, ColdMaximumHitTaken: 900, LightningMaximumHitTaken: 900 },
      [["Elemental Max Hit", "900"]],
    ],
    [
      "differing elemental max hits get a row each",
      { FireMaximumHitTaken: 900, ColdMaximumHitTaken: 800, LightningMaximumHitTaken: 900 },
      [
        ["Fire Max Hit", "900"],
        ["Cold Max Hit", "800"],
        ["Lightning Max Hit", "900"],
      ],
    ],
    [
      "split evasion shows the per-type chances",
      { EvadeChance: 30, MeleeEvadeChance: 30, splitEvade: true },
      [["Melee Evade Chance", "30%"]],
    ],
    [
      "a trigger rate replaces the hit rate",
      { Speed: 2.5, HitSpeed: 2.5, TriggerTime: 0.4 },
      [["Effective Trigger Rate", "2.50"]],
    ],
    ["%Inc Life needs more than 1 Life", { "Spec:LifeInc": 50, Life: 1 }, [["Total Life", "1"]]],
    [
      "life recoverable shows only below unreserved life",
      { LifeRecoverable: 800, LifeUnreserved: 900, Life: 1000 },
      [
        ["Total Life", "1,000"],
        ["Unreserved Life", "900"],
        ["Life Recoverable", "800"],
      ],
    ],
  ])("%s", (_, output, expected) => {
    expect(shown(output)).toEqual(expected);
  });

  it("shows total DoT DPS only when it differs from every single DoT", () => {
    expect(shown({ TotalDotDPS: 50, IgniteDPS: 50 })).toEqual([["Ignite DPS", "50.0"]]);
    expect(shown({ TotalDotDPS: 80, IgniteDPS: 50 })).toEqual([
      ["Ignite DPS", "50.0"],
      ["Total DoT DPS", "80.0"],
    ]);
  });
});

describe("shownStat negative values", () => {
  function negatives(output: Output): string[] {
    return STAT_ROWS.flatMap((def) =>
      shownStat(def, output)?.negative === true ? [def.label] : [],
    );
  }

  it.each<[string, Output, string[]]>([
    ["a value below zero", { NetLifeRegen: -3, NetManaRegen: 3 }, ["Net Life Recovery"]],
    ["a value shown as zero but below it", { NetLifeRegen: -0.04 }, ["Net Life Recovery"]],
    ["a modifier below 100% that is not below zero", { EffectiveMovementSpeedMod: 0.9 }, []],
    [
      "unreserved life at zero",
      { Life: 100, LifeUnreserved: 0, LifeUnreservedPercent: 0 },
      ["Unreserved Life", "Unreserved Life"],
    ],
    ["unreserved mana at zero", { Mana: 100, ManaUnreserved: 0 }, []],
  ])("marks %s as PoB colours it", (_, output, expected) => {
    expect(negatives(output)).toEqual(expected);
  });
});

describe("collectWarnings", () => {
  it.each<[string, Output, string[]]>([
    [
      "Precise Technique with accuracy below life",
      { MainHandAccuracy: 999, OffHandAccuracy: 1000, Life: 1000, PreciseTechnique: true },
      ["You do not have enough Accuracy for Precise Technique"],
    ],
    ["a DoT one below the cap", { BleedDPS: DOT_DPS_CAP - 1 }, []],
    ["a DoT at the cap", { BleedDPS: DOT_DPS_CAP }, ["Bleed DPS exceeds in game limit"]],
    [
      "full DoT DPS at the cap",
      { FullDotDPS: DOT_DPS_CAP },
      ["Full Dot DPS exceeds in game limit"],
    ],
    [
      "total DoT DPS differing from every single DoT",
      { TotalDotDPS: DOT_DPS_CAP, PoisonDPS: DOT_DPS_CAP },
      ["Poison DPS exceeds in game limit", "DoT DPS exceeds in game limit"],
    ],
    [
      "total DoT DPS equal to a single DoT",
      { TotalDotDPS: DOT_DPS_CAP, IgniteDPS: DOT_DPS_CAP },
      ["Ignite DPS exceeds in game limit"],
    ],
    [
      "unreserved life at zero",
      { Life: 100, LifeUnreserved: 0 },
      ["Your unreserved Life is below 1"],
    ],
    ["a met requirement", { Str: 50, ReqStr: 50 }, []],
  ])("for %s", (_, output, expected) => {
    expect(collectWarnings(STAT_GROUPS, output)).toEqual(expected);
  });

  it("lists a repeated message once", () => {
    expect(collectWarnings([...STAT_GROUPS, ...STAT_GROUPS], { ReqDex: 30, Dex: 10 })).toEqual([
      "You do not meet the Dexterity requirement.",
    ]);
  });
});

describe("statLabel", () => {
  it("names an over-cap stat by its row", () => {
    expect(statLabel("SpellSuppressionChanceOverCap")).toBe("Spell Suppression Chance");
  });
});

describe("STAT_COLOURS", () => {
  it("each has a stat mark class drawn in its token colour", () => {
    expect(
      STAT_COLOURS.filter(
        (colour) => !css.includes(`.${colour} {\n  background: var(--tc-color-stat-${colour});\n}`),
      ),
    ).toEqual([]);
  });
});
