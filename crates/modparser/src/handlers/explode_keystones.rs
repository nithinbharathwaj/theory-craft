//! The "Explode mods" to "Legacy support" sections of `specialModList`
//! (design note 0007 §7.4, M2-11).

// Behaviour reference: Modules/ModParser.lua specialModList (lines 2394, 2397, 2400, 2403, 2406,
// 2409, 2412, 2415, 2418, 2421, 2424, 2427, 2430, 2433, 2436, 2439, 2442, 2445, 2450, 2453, 2456,
// 2459, 2462, 2465, 2470, 2471, 2472, 2477, 2481, 2482, 2487, 2510, 2512, 2513, 2514, 2528, 2529,
// 2530, 2531, 2532, 2548, 2565, 2574, 2575, 2576, 2577, 2578, 2579, 2583, 2589, 2610, 2618, 2622,
// 2630, 2633, 2649, 2666, 2674, 2675, 2679, 2681, 2684, 2688, 2696, 2706, 2711, 2712, 2713, 2714,
// 2715, 2716, 2717, 2724, 2725, 2726, 2727, 2731, 2737, 2746, 2751, 2756, 2760, 2764, 2765, 2766,
// 2767, 2781, 2788),
// explodeFunc (line 2361), parseLeechRateMod (line 2380) @ 60e8e7c4

use tc_core::ParseResult;
use tc_core::calc::pob_math::lua::{Scalar, tonumber};
use tc_core::model::{
    HiddenTags, KeywordFlags, ModFlags, ModKind, ModName, ModValue, Modifier, TableKey, Tag,
};

use super::combinators::Field::{
    self, Arg as Param, Bool, Quotient, SkillTypeUpper, Str, Strs, Table, ToNumber, Upper,
};
use super::combinators::Source::{self, Cap, First};
use super::combinators::{
    Mods, Num, Stat, StatName, TagLit, TagTable, cap, convert, field, flag, global, lit, num, per,
    skill_type, stat, stat_upper, table, while_,
};
use super::{Arg, Args, Binding, HandlerCx, HandlerError, SpecialHandler};
use crate::pipeline::mod_bytes;

/// `{ type = "ActorCondition", actor = "enemy", var = "Cursed" }`.
const CURSED: TagLit = table(&[ACTOR, ENEMY, ("var", Str("Cursed"))]);

/// `{ type = "ActorCondition", actor = "enemy", var = "Shocked" }`.
const SHOCKED: TagLit = table(&[ACTOR, ENEMY, ("var", Str("Shocked"))]);

/// `{ type = "ActorCondition", actor = "enemy", var = "Bleeding" }`.
const BLEEDING: TagLit = table(&[ACTOR, ENEMY, ("var", Str("Bleeding"))]);

/// `{ type = "ActorCondition", actor = "enemy", var = "Burning" }`.
const BURNING: TagLit = table(&[ACTOR, ENEMY, ("var", Str("Burning"))]);

/// `type = "ActorCondition"`.
const ACTOR: (&str, Field) = ("type", Str("ActorCondition"));

/// `actor = "enemy"`.
const ENEMY: (&str, Field) = ("actor", Str("enemy"));

/// `{ type = "SkillType", skillType = SkillType[firstToUpper(x)] }`, `x` the first capture.
const NAMED_TYPE: TagLit = table(&[
    ("type", Str("SkillType")),
    ("skillType", SkillTypeUpper(Cap(1))),
]);

/// `{ type = "ActorCondition", actor = "enemy", var = "OnFungalGround" }`.
const ON_FUNGAL_GROUND: TagLit = table(&[ACTOR, ENEMY, ("var", Str("OnFungalGround"))]);

/// `{ type = "ActorCondition", actor = "enemy", var = "Taunted" }`.
const TAUNTED: TagLit = table(&[ACTOR, ENEMY, ("var", Str("Taunted"))]);

/// `{ type = "MultiplierThreshold", var = "NearbyCorpse", threshold = 1 }`.
const NEAR_CORPSE: TagLit = table(&[
    ("type", Str("MultiplierThreshold")),
    ("var", Str("NearbyCorpse")),
    ("threshold", Field::Num(1.0)),
]);

/// `{ type = "MultiplierThreshold", var = "GraspingVinesAffectingEnemy", threshold = num }`.
const GRASPING_VINES: TagLit = table(&[
    ("type", Str("MultiplierThreshold")),
    ("var", Str("GraspingVinesAffectingEnemy")),
    ("threshold", Param(First)),
]);

/// `{ type = "SkillType", skillType = SkillType.Aura, neg = true }`.
const NOT_AURA: TagLit = table(&[
    ("type", Str("SkillType")),
    ("skillType", Field::SkillType("Aura")),
    ("neg", Bool(true)),
]);

/// `{ type = "Condition", varList = { "HitByColdDamage", "HitByLightningDamage" } }`.
const HIT_BY_COLD_OR_LIGHTNING: TagLit = table(&[
    ("type", Str("Condition")),
    (
        "varList",
        Strs(&["HitByColdDamage", "HitByLightningDamage"]),
    ),
]);

/// `{ type = "Condition", varList = { "HitByFireDamage", "HitByLightningDamage" } }`.
const HIT_BY_FIRE_OR_LIGHTNING: TagLit = table(&[
    ("type", Str("Condition")),
    (
        "varList",
        Strs(&["HitByFireDamage", "HitByLightningDamage"]),
    ),
]);

/// `{ type = "Condition", varList = { "HitByFireDamage", "HitByColdDamage" } }`.
const HIT_BY_FIRE_OR_COLD: TagLit = table(&[
    ("type", Str("Condition")),
    ("varList", Strs(&["HitByFireDamage", "HitByColdDamage"])),
]);

/// `{ type = "Condition", var = "HitByFireDamage", neg = true }`.
const NOT_HIT_BY_FIRE: TagLit = table(&[
    ("type", Str("Condition")),
    ("var", Str("HitByFireDamage")),
    ("neg", Bool(true)),
]);

/// `{ type = "Condition", var = "HitByColdDamage", neg = true }`.
const NOT_HIT_BY_COLD: TagLit = table(&[
    ("type", Str("Condition")),
    ("var", Str("HitByColdDamage")),
    ("neg", Bool(true)),
]);

/// `{ type = "Condition", var = "HitByLightningDamage", neg = true }`.
const NOT_HIT_BY_LIGHTNING: TagLit = table(&[
    ("type", Str("Condition")),
    ("var", Str("HitByLightningDamage")),
    ("neg", Bool(true)),
]);

/// `{ type = "Condition", var = "ArmourMax", neg = true }`.
const NOT_ARMOUR_MAX: TagLit = table(&[
    ("type", Str("Condition")),
    ("var", Str("ArmourMax")),
    ("neg", Bool(true)),
]);

/// `{ type = "Condition", var = "ArmourAvg", neg = true }`.
const NOT_ARMOUR_AVG: TagLit = table(&[
    ("type", Str("Condition")),
    ("var", Str("ArmourAvg")),
    ("neg", Bool(true)),
]);

/// `{ type = "SkillName", skillNameList = { "Volcanic Fissure", "Molten Strike" },
/// includeTransfigured = true }`.
const FISSURE_OR_MOLTEN_STRIKE: TagLit = table(&[
    ("type", Str("SkillName")),
    (
        "skillNameList",
        Strs(&["Volcanic Fissure", "Molten Strike"]),
    ),
    ("includeTransfigured", Bool(true)),
]);

/// `{ type = "Multiplier", var = "BeenHitRecently", limit = cap / numChance }`.
const BEEN_HIT_RECENTLY: TagLit = per("BeenHitRecently").limit(Quotient(Cap(2), First)).tag();

/// The two conditions of the one-handed martial weapon keystone.
const ONE_HANDED_EMPTY_OFF_HAND: &[TagLit] =
    &[while_("UsingOneHandedWeapon"), while_("OffHandIsEmpty")];

/// `mod("EnemyModifier", "LIST", { mod = mod("BlindEffect", "INC", num) })`.
const BLIND_EFFECT: Mods<1> = Mods([stat("BlindEffect").inc(num()).inside("EnemyModifier")]);

/// `mod("Armour", "BASE", 1, { type = "PercentStat", stat = "StrRequirementsOn<slot>",
/// percent = num })` for boots, gloves and helmet.
const STRENGTH_REQUIREMENTS_AS_ARMOUR: Mods<3> = Mods([
    stat("Armour").base(lit(1.0)).tag(table(&[
        ("type", Str("PercentStat")),
        ("stat", Str("StrRequirementsOnBoots")),
        ("percent", Param(First)),
    ])),
    stat("Armour").base(lit(1.0)).tag(table(&[
        ("type", Str("PercentStat")),
        ("stat", Str("StrRequirementsOnGloves")),
        ("percent", Param(First)),
    ])),
    stat("Armour").base(lit(1.0)).tag(table(&[
        ("type", Str("PercentStat")),
        ("stat", Str("StrRequirementsOnHelmet")),
        ("percent", Param(First)),
    ])),
]);

pub(super) const BINDINGS: &[Binding] = &[
    Binding::special(
        "^convert (%d+)%% of maximum energy shield to maximum mana$",
        "753f82a0f1a88a6c",
        &Mods([stat("EnergyShieldConvertToMana").base(num())]),
    ),
    Binding::special(
        "^you take (%d+)%% of damage from blocked hits$",
        "3637886e1201e30f",
        &Mods([stat("BlockEffect").base(num())]),
    ),
    Binding::special(
        "^(%d+)%% of damage taken bypasses energy shield$",
        "93db24aeaac56535",
        &Mods([
            stat("PhysicalEnergyShieldBypass").base(num()),
            stat("LightningEnergyShieldBypass").base(num()),
            stat("ColdEnergyShieldBypass").base(num()),
            stat("FireEnergyShieldBypass").base(num()),
            stat("ChaosEnergyShieldBypass").base(num()),
        ]),
    ),
    Binding::special(
        "^(%d+)%% increased maximum energy shield$",
        "99518a3258caba27",
        &Mods([stat("EnergyShield").inc(num()).tag(global())]),
    ),
    Binding::special(
        "^%+?(%d+)%% of armour (a?l?s?o? ?)applies to elemental damage$",
        "3f8da8444c3da033",
        &Mods([
            stat("ArmourAppliesToFireDamageTaken").base(num()),
            stat("ArmourAppliesToColdDamageTaken").base(num()),
            stat("ArmourAppliesToLightningDamageTaken").base(num()),
        ]),
    ),
    Binding::special(
        "^using a mana flask grants guard equal to (%d+)%% of flask's recovery amount for 4 seconds$",
        "505431a740cd7e1e",
        &Mods([stat("GuardFromManaFlaskRecovery").base(num())]),
    ),
    Binding::special(
        "^life flasks applied to you grant guard for 4 seconds equal to (%d+)%% of the life recovery they apply$",
        "f280618638b68f30",
        &Mods([stat("GuardFromLifeFlaskRecovery").base(num())]),
    ),
    Binding::special(
        "^also grants (%d+) guard$",
        "0758ae4245899c87",
        &Mods([
            stat("GuardAbsorbRate").base(lit(100.0)),
            stat("GuardAbsorbLimit").max(num()),
        ]),
    ),
    Binding::special(
        "^take (%d+)%% less damage from hits while dodge rolling$",
        "dea7f5b91428da6c",
        &Mods([stat("DamageTakenWhenHit")
            .more(num().neg())
            .tag(while_("InDodgeRoll"))]),
    ),
    Binding::special(
        "^(%d+)%% increased blind effect$",
        "fb35825d3b07cb57",
        &BLIND_EFFECT,
    ),
    Binding::special(
        "^(%d+)%% global chance to blind enemies on hit$",
        "5af4511df4b49a20",
        &Mods([stat("BlindChance").base(num())]),
    ),
    Binding::special(
        "^%+?(%d+)%% of armour also applies to (%a+) damage$",
        "e5f6df0428e451dd",
        &Mods([stat_upper("ArmourAppliesTo", Cap(2), "DamageTaken").base(num())]),
    ),
    Binding::special(
        "^gain armour equal to (%d+)%% of total strength requirements of equipped boots, gloves and helmet$",
        "81993890a9db49c8",
        &STRENGTH_REQUIREMENTS_AS_ARMOUR,
    ),
    Binding::special(
        "^leech ([%a ]+) (%d+)%% faster$",
        "bf481ed55275b4c7",
        &LeechRate {
            of: StatName::inc,
            negate: false,
        },
    ),
    Binding::special(
        "^leech ([%a ]+) (%d+)%% slower$",
        "888a866fd3924b87",
        &LeechRate {
            of: StatName::inc,
            negate: true,
        },
    ),
    Binding::special(
        "^leech ([%a ]+) (%d+)%% more quickly$",
        "b8b64d78aec008b0",
        &LeechRate {
            of: StatName::more,
            negate: false,
        },
    ),
    Binding::special(
        "^leech ([%a ]+) (%d+)%% less quickly$",
        "0dbbabe4506379c1",
        &LeechRate {
            of: StatName::more,
            negate: true,
        },
    ),
    Binding::special(
        "^lose (%d+)%% life per second while you have no runic ward during effect$",
        "df5ecedb1036381c",
        &Mods([stat("LifeDegenPercent")
            .base(num())
            .tags(&[while_("NoRunicWard"), while_("UsingFlask")])]),
    ),
    Binding::special(
        "^(%d+)%% faster dodge roll$",
        "1128c7fc5a53980d",
        &Mods([stat("DodgeRollSpeed").inc(num())]),
    ),
    Binding::special(
        "^(%d+) rage regenerated for every (%d+) mana regeneration per second$",
        "d1e39d7adff0a908",
        &Mods([
            stat("RageRegen").base(num()).tag(table(&[
                ("type", Str("PerStat")),
                ("stat", Str("ManaRegen")),
                ("div", ToNumber(Cap(2))),
            ])),
            flag("Condition:CanGainRage"),
        ]),
    ),
    Binding::special(
        "^(%w+) recovery from regeneration is not applied$",
        "44e611a402ceccba",
        &Mods([stat_upper("UnaffectedBy", Cap(1), "Regen").flag()]),
    ),
    Binding::special(
        "^leech (%d+)%% faster$",
        "ca20d186bd37b1d9",
        &Mods([
            stat("LifeLeechRate").inc(num()),
            stat("ManaLeechRate").inc(num()),
            stat("EnergyShieldLeechRate").inc(num()),
        ]),
    ),
    Binding::special(
        "^skills cost %+(%d+) rage$",
        "71b8ffa55659eb05",
        &Mods([stat("RageCostBase").base(num())]),
    ),
    Binding::special(
        "^skills have %+(%d+) to rage cost$",
        "22d03339679541fe",
        &Mods([
            stat("RageCostBase").base(num()),
            flag("Condition:CanGainRage"),
        ]),
    ),
    Binding::special(
        "^regenerate ([%d%.]+) life per second per maximum energy shield$",
        "783c388d44dc429e",
        &Mods([stat("LifeRegen").base(num()).tag(table(&[
            ("type", Str("PerStat")),
            ("stat", Str("MaximumEnergyShield")),
            ("div", Field::Num(1.0)),
        ]))]),
    ),
    Binding::special(
        "^while not on full life, sacrifice ([%d%.]+)%% of ?m?a?x?i?m?u?m? mana per second to recover that much life$",
        "0dcc73ba89abc039",
        &Mods([
            stat("ManaDegenPercent").base(num()).tag(table(&[
                ("type", Str("Condition")),
                ("var", Str("FullLife")),
                ("neg", Bool(true)),
            ])),
            stat("LifeRecovery").base(lit(1.0)).tags(&[
                table(&[
                    ("type", Str("PercentStat")),
                    ("stat", Str("Mana")),
                    ("percent", Param(First)),
                ]),
                table(&[
                    ("type", Str("Condition")),
                    ("var", Str("FullLife")),
                    ("neg", Bool(true)),
                ]),
            ]),
        ]),
    ),
    Binding::special(
        "^maximum (%a+) damage reduction is (%d+)%%$",
        "0a1cce25ee8c119e",
        &Mods([stat_upper("", Cap(1), "DamageReductionMax").max(field(ToNumber(Cap(2))))]),
    ),
    Binding::special(
        "^(%d+)%% life recovery from flasks also applies to runic ward$",
        "9322005c88c02ab5",
        &Mods([stat("LifeFlaskRecoveryAppliesToWard").base(num())]),
    ),
    Binding::special(
        "^iron grip$",
        "7189f2372fb0d4c9",
        &Mods([
            stat("Damage")
                .inc(lit(1.0))
                .flags(ModFlags::SPELL)
                .tag(table(&[
                    ("type", Str("PerStat")),
                    ("stat", Str("Str")),
                    ("div", Field::Num(2.0)),
                ])),
            flag("NoStrBonusToLife"),
        ]),
    ),
    Binding::special(
        "^iron will$",
        "deda285e21bae6f5",
        &Mods([
            stat("Damage")
                .inc(lit(1.0))
                .flags(ModFlags::PROJECTILE.union(ModFlags::ATTACK))
                .tag(table(&[
                    ("type", Str("PerStat")),
                    ("stat", Str("Str")),
                    ("div", Field::Num(2.0)),
                ])),
            flag("NoStrBonusToLife"),
        ]),
    ),
    Binding::special(
        "^(%a+) damage from (%a+) spells contributes to flammability and ignite magnitudes$",
        "7857d2f520afdd18",
        &Mods([stat_upper("", Cap(1), "CanIgnite").flag().tags(&[
            skill_type("Spell"),
            table(&[
                ("type", Str("SkillType")),
                ("skillType", SkillTypeUpper(Cap(2))),
            ]),
        ])]),
    ),
    Binding::special(
        "^ignite inflicted with (%a+) spells deals chaos damage instead of fire damage$",
        "9df4ccaeda84c469",
        &Mods([
            flag("IgniteToChaos").tags(&[
                skill_type("Spell"),
                table(&[
                    ("type", Str("SkillType")),
                    ("skillType", SkillTypeUpper(Cap(1))),
                ]),
            ]),
            stat("SkillData")
                .list(field(Table(&[
                    ("key", Str("IgniteToChaos")),
                    ("value", Bool(true)),
                ])))
                .tags(&[
                    skill_type("Spell"),
                    table(&[
                        ("type", Str("SkillType")),
                        ("skillType", SkillTypeUpper(Cap(1))),
                    ]),
                ]),
        ]),
    ),
    Binding::special(
        "^hits treat (%a+) enemy monster elemental resistance values as inverted$",
        "963c86443ca5812f",
        &inverted_resistances,
    ),
    Binding::special(
        "^enemies you kill have a (%d+)%% chance to explode, dealing a (.+) of their maximum life as (.+) damage$",
        "0db02790d90e77aa",
        &by_chance(&[]),
    ),
    Binding::special(
        "^enemies you kill with empowered attacks have a (%d+)%% chance to explode, dealing a (.+) of their maximum life as (.+) damage$",
        "7ab65bc7ca83f627",
        &by_chance(&[]),
    ),
    Binding::special(
        "^cursed enemies killed by you, or by allies in your presence, have a (%d+)%% chance to explode, dealing a (.+) of their maximum life as (.+) damage$",
        "d5aecd4ad8b914f6",
        &by_chance(&[CURSED]),
    ),
    Binding::special(
        "^causes enemies to explode on critical kill, for (%d+)%% of their life as (.+) damage$",
        "b881d182ff7d1659",
        &always(&[]),
    ),
    Binding::special(
        "^enemies killed with attack or spell hits explode, dealing (%d+)%% of their life as (.+) damage$",
        "1b41ee2449156a06",
        &always(&[]),
    ),
    Binding::special(
        "^shocked enemies you kill explode, dealing (%d+)%% of their life as (.+) damage which cannot shock$",
        "56fd2b7fac87bbb4",
        &always(&[SHOCKED]),
    ),
    Binding::special(
        "^bleeding enemies you kill explode, dealing (%d+)%% of their maximum life as (.+) damage$",
        "618df2c506c1a83c",
        &always(&[BLEEDING]),
    ),
    Binding::special(
        "^burning enemies you kill have a (%d+)%% chance to explode, dealing a (.+) of their maximum life as (.+) damage$",
        "dc5ad0599f38aaf4",
        &by_chance(&[BURNING]),
    ),
    Binding::special(
        "^warcries explode corpses dealing (%d+)%% of their life as (.+) damage$",
        "0d5d46767d8a42da",
        &always(&[]),
    ),
    Binding::special(
        "^(%d+)%% chance for enemies you kill to explode, dealing (%d+)%% of their maximum life as (.+) damage$",
        "07a93b3604eed331",
        &by_chance(&[]),
    ),
    Binding::special(
        "^(%a+) skills convert (%d+)%% of (%a+) damage to (%a+) damage$",
        "3a4c4b796ede221f",
        &Mods([convert(Cap(3), Cap(4), cap(2)).tag(NAMED_TYPE)]),
    ),
    Binding::special(
        "^(%a+) spells convert (%d+)%% of (%a+) damage to (%a+) damage$",
        "c38bffbcf2a55177",
        &Mods([convert(Cap(3), Cap(4), cap(2))
            .tag(skill_type("Spell"))
            .tags(&[NAMED_TYPE])]),
    ),
    Binding::special(
        "^base (%a+) duration is (%d+) seconds?$",
        "c8ae973fb3879f2d",
        &base_duration,
    ),
    Binding::special(
        "^enemies you kill have ?a? ?(%d+)%% chance to explode, dealing (%d+)%% of their maximum life as (.+) damage$",
        "c79f79d27edac8d0",
        &by_chance(&[]),
    ),
    Binding::special(
        "^enemies you or your totems kill have (%d+)%% chance to explode, dealing (%d+)%% of their maximum life as (.+) damage$",
        "7d41a5a9a1dd4d5a",
        &by_chance(&[]),
    ),
    Binding::special(
        "^enemies you kill while using pride have (%d+)%% chance to explode, dealing a (.+) of their maximum life as (.+) damage$",
        "0f11c1eb3e385b05",
        &by_chance(&[while_("AffectedByPride")]),
    ),
    Binding::special(
        "^enemies you kill during effect have a (%d+)%% chance to explode, dealing a (.+) of their maximum life as damage of a random element$",
        "28414f298b348c13",
        &random_element(&[while_("UsingFlask")]),
    ),
    Binding::special(
        "^enemies you kill while affected by glorious madness have a (%d+)%% chance to explode, dealing a (.+) of their life as (.+) damage$",
        "67443de5bb81765d",
        &by_chance(&[while_("AffectedByGloriousMadness")]),
    ),
    Binding::special(
        "^enemies killed with wand hits have a (%d+)%% chance to explode, dealing a (.+) of their life as (.+) damage$",
        "db940db6d3ec11dc",
        &by_chance(&[while_("UsingWand")]),
    ),
    Binding::special(
        "^cursed enemies you or your minions kill have a (%d+)%% chance to explode, dealing a (.+) of their maximum life as (.+) damage$",
        "c1dee1af53a8170d",
        &by_chance(&[CURSED]),
    ),
    Binding::special(
        "^enemies you kill explode, dealing (%d+)%% of their life as (.+) damage$",
        "035874239e44982b",
        &always(&[]),
    ),
    Binding::special(
        "^enemies on fungal ground you kill explode, dealing (%d+)%% of their life as (.+) damage$",
        "67889556fd5ddfa3",
        &always(&[ON_FUNGAL_GROUND]),
    ),
    Binding::special(
        "^enemies killed near corpses affected by your curses explode, dealing (%d+)%% of their life as (.+) damage$",
        "b40fe611b497c207",
        &always(&[NEAR_CORPSE, CURSED]),
    ),
    Binding::special(
        "^enemies taunted by your warcries explode on death, dealing (%d+)%% of their maximum life as (.+) damage$",
        "c792ab9841e752a2",
        &always(&[TAUNTED, while_("UsedWarcryRecently")]),
    ),
    Binding::special(
        "^totems explode on death, dealing (%d+)%% of their life as (.+) damage$",
        "9df4922130288942",
        &always(&[]),
    ),
    Binding::special(
        "^nearby corpses explode when you warcry, dealing (%d+)%% of their life as (.+) damage$",
        "5c3656d711c251b1",
        &always(&[]),
    ),
    Binding::special(
        "^(%d+)%% more skill speed while off hand is empty and you have a one%-handed martial weapon equipped in your main hand$",
        "59a9f130ff4e662f",
        &Mods([
            stat("Speed").more(num()).tags(ONE_HANDED_EMPTY_OFF_HAND),
            stat("WarcrySpeed")
                .more(num())
                .tags(ONE_HANDED_EMPTY_OFF_HAND),
            stat("TotemPlacementSpeed")
                .more(num())
                .tags(ONE_HANDED_EMPTY_OFF_HAND),
        ]),
    ),
    Binding::special(
        "^(%w+) recovery from non%-instant leech is not applied$",
        "98cb8674290ae849",
        &Mods([stat_upper("UnaffectedByNonInstant", Cap(1), "Leech").flag()]),
    ),
    Binding::special(
        "^maximum chance to dodge spell hits is (%d+)%%$",
        "43d6f596b3a529ea",
        &Mods([stat("SpellDodgeChanceMax")
            .override_(num())
            .source("Acrobatics")]),
    ),
    Binding::special(
        "^(%d+)%% increased effect of blind from melee weapons$",
        "3becac69bb694685",
        &BLIND_EFFECT,
    ),
    Binding::special(
        "^%+(%d+)%% chance to block spell damage for each (%d+)%% overcapped chance to block attack damage$",
        "c266e5aed38805ab",
        &Mods([stat("SpellBlockChance").base(num()).tag(table(&[
            ("type", Str("PerStat")),
            ("stat", Str("BlockChanceOverCap")),
            ("div", ToNumber(Cap(2))),
        ]))]),
    ),
    Binding::special(
        "^(%d+)%% of physical, cold and lightning damage converted to fire damage$",
        "8b90f2ff2e1d43ad",
        &Mods([
            stat("PhysicalDamageConvertToFire").base(num()),
            stat("LightningDamageConvertToFire").base(num()),
            stat("ColdDamageConvertToFire").base(num()),
        ]),
    ),
    Binding::special(
        "^non%-aura vaal skills require (%d+)%% reduced souls per use during effect$",
        "bbd4461b34c17201",
        &Mods([stat("SoulCost").inc(num().neg()).tags(&[
            while_("UsingFlask"),
            NOT_AURA,
            skill_type("Vaal"),
        ])]),
    ),
    Binding::special(
        "^non%-aura vaal skills require (%d+)%% reduced souls per use$",
        "757f8bca3e5d482e",
        &Mods([stat("SoulCost")
            .inc(num().neg())
            .tags(&[NOT_AURA, skill_type("Vaal")])]),
    ),
    Binding::special(
        "^vaal skills used during effect have (%d+)%% reduced soul gain prevention duration$",
        "dee38c4760f2e650",
        &Mods([stat("SoulGainPreventionDuration")
            .inc(num().neg())
            .tags(&[while_("UsingFlask"), skill_type("Vaal")])]),
    ),
    Binding::special(
        "^vaal volcanic fissure and vaal molten strike have (%d+)%% reduced soul gain prevention duration$",
        "2d19b57f180dd8af",
        &Mods([stat("SoulGainPreventionDuration")
            .inc(num().neg())
            .tags(&[FISSURE_OR_MOLTEN_STRIKE, skill_type("Vaal")])]),
    ),
    Binding::special(
        "^hits that deal elemental damage remove exposure to those elements and inflict exposure to other elements exposure inflicted this way applies (%-%d+)%% to resistances$",
        "139dcae088d36900",
        &Mods([
            flag("ElementalEquilibrium"),
            stat("FireExposure")
                .base(num())
                .tag(HIT_BY_COLD_OR_LIGHTNING)
                .inside("EnemyModifier"),
            stat("ColdExposure")
                .base(num())
                .tag(HIT_BY_FIRE_OR_LIGHTNING)
                .inside("EnemyModifier"),
            stat("LightningExposure")
                .base(num())
                .tag(HIT_BY_FIRE_OR_COLD)
                .inside("EnemyModifier"),
        ]),
    ),
    Binding::special(
        "^enemies you hit with elemental damage temporarily get (%+%d+)%% resistance to those elements and (%-%d+)%% resistance to other elements$",
        "730fa43e3979c458",
        &Mods([
            flag("ElementalEquilibrium"),
            flag("ElementalEquilibriumLegacy"),
            stat("FireResist")
                .base(num())
                .tag(while_("HitByFireDamage"))
                .inside("EnemyModifier"),
            stat("FireResist")
                .base(field(ToNumber(Cap(2))))
                .tags(&[NOT_HIT_BY_FIRE, HIT_BY_COLD_OR_LIGHTNING])
                .inside("EnemyModifier"),
            stat("ColdResist")
                .base(num())
                .tag(while_("HitByColdDamage"))
                .inside("EnemyModifier"),
            stat("ColdResist")
                .base(field(ToNumber(Cap(2))))
                .tags(&[NOT_HIT_BY_COLD, HIT_BY_FIRE_OR_LIGHTNING])
                .inside("EnemyModifier"),
            stat("LightningResist")
                .base(num())
                .tag(while_("HitByLightningDamage"))
                .inside("EnemyModifier"),
            stat("LightningResist")
                .base(field(ToNumber(Cap(2))))
                .tags(&[NOT_HIT_BY_LIGHTNING, HIT_BY_FIRE_OR_COLD])
                .inside("EnemyModifier"),
        ]),
    ),
    Binding::special(
        "^modifiers to critical damage bonus also apply to damage over time multiplier for ailments from critical hits at (%d+)%% of their value$",
        "a3cc4d5698cfd5bd",
        &Mods([stat("CritMultiplierAppliesToDegen").base(num())]),
    ),
    Binding::special(
        "^you can inflict bleeding on an enemy up to (%d+) times?$",
        "7e8b135eddc72f72",
        &Mods([
            stat("BleedStacksMax").override_(num()),
            flag("Condition:HaveCrimsonDance"),
        ]),
    ),
    Binding::special(
        "^all damage inflicts poison against enemies affected by at least (%d+) grasping vines$",
        "49d2f6be59f31910",
        &Mods([
            stat("PoisonChance").base(lit(100.0)).tag(GRASPING_VINES),
            flag("FireCanPoison").tag(GRASPING_VINES),
            flag("ColdCanPoison").tag(GRASPING_VINES),
            flag("LightningCanPoison").tag(GRASPING_VINES),
        ]),
    ),
    Binding::special(
        "^gain (%d+) grasping vines each second while stationary$",
        "040321f56dbc26b0",
        &Mods([stat("Multiplier:GraspingVinesCount").base(num()).tags(&[
            per("StationarySeconds")
                .limit(Field::Num(10.0))
                .limit_total()
                .tag(),
            while_("Stationary"),
        ])]),
    ),
    Binding::special(
        "^auras from your skills have (%d+)%% more effect on you$",
        "b4a4c049cb5aa4b7",
        &Mods([stat("SkillAuraEffectOnSelf").more(num())]),
    ),
    Binding::special(
        "^auras from your skills have (%d+)%% increased effect on you$",
        "cde41b74e5c35e44",
        &Mods([stat("SkillAuraEffectOnSelf").inc(num())]),
    ),
    Binding::special(
        "^maximum energy shield is (%d+)$",
        "67823081011394e7",
        &Mods([stat("EnergyShield").override_(num())]),
    ),
    Binding::special(
        "^(%d+)%% of armour applies to fire, cold and lightning damage taken from hits$",
        "90daabbed1e78367",
        &Mods([
            stat("ArmourAppliesToFireDamageTaken").base(num()),
            stat("ArmourAppliesToColdDamageTaken").base(num()),
            stat("ArmourAppliesToLightningDamageTaken").base(num()),
        ]),
    ),
    Binding::special(
        "^armour also applies to (%a+) damage taken from hits$",
        "d761800f97218a25",
        &Mods([stat_upper("ArmourAppliesTo", Cap(1), "DamageTaken").base(lit(100.0))]),
    ),
    Binding::special(
        "^armour also applies to (%a+) damage$",
        "75cfaad4fbe0883c",
        &Mods([stat_upper("ArmourAppliesTo", Cap(1), "DamageTaken").base(lit(100.0))]),
    ),
    Binding::special(
        "^%+?(%d+)%% of armour also applies to (%a+) damage taken from hits$",
        "b80cc4eebd117386",
        &Mods([stat_upper("ArmourAppliesTo", Cap(2), "DamageTaken").base(num())]),
    ),
    Binding::special(
        "^%+?(%d+)%% of armour also applies to (%a+) damage while on full energy shield$",
        "6bab3c6395de80c0",
        &Mods([stat_upper("ArmourAppliesTo", Cap(2), "DamageTaken")
            .base(num())
            .tag(while_("FullEnergyShield"))]),
    ),
    Binding::special(
        "^maximum damage reduction for any damage type is (%d+)%%$",
        "93a846751f92ed60",
        &Mods([stat("DamageReductionMax").max(num())]),
    ),
    Binding::special(
        "^(%d+)%% more attack damage if accuracy rating is higher than maximum life$",
        "92c57b40a53a02c4",
        &Mods([
            stat("Damage")
                .more(num())
                .source("Damage")
                .flags(ModFlags::ATTACK)
                .tags(&[
                    while_("MainHandAccRatingHigherThanMaxLife"),
                    while_("MainHandAttack"),
                ]),
            stat("Damage")
                .more(num())
                .source("Damage")
                .flags(ModFlags::ATTACK)
                .tags(&[
                    while_("OffHandAccRatingHigherThanMaxLife"),
                    while_("OffHandAttack"),
                ]),
        ]),
    ),
    Binding::special(
        "^(%d+)%% chance to defend with double your armour for each time you've been hit by an enemy recently, up to (%d+)%%$",
        "395cd9eded6feeec",
        &DoubleArmour {
            average: &[while_("ArmourAvg"), BEEN_HIT_RECENTLY],
            least: &[NOT_ARMOUR_MAX, NOT_ARMOUR_AVG, BEEN_HIT_RECENTLY],
        },
    ),
    Binding::special(
        "^(%d+)%% of strength requirements from boots, gloves and helmets also added to armour$",
        "0f59a8ffefbd62ee",
        &STRENGTH_REQUIREMENTS_AS_ARMOUR,
    ),
    Binding::special(
        "^(%d+)%% chance to defend with double armour$",
        "e2c0ba1907664964",
        &DoubleArmour {
            average: &[while_("ArmourAvg")],
            least: &[NOT_ARMOUR_MAX, NOT_ARMOUR_AVG],
        },
    ),
];

/// PoB's `explodeFunc(chance, amount, type, ...)`: `{ mod("ExplodeMod", "LIST", { type =
/// firstToUpper(type), value = chance, amount = amountNumber, keyOfScaledMod = "value" }, ...),
/// flag("CanExplode") }`, where `amountNumber` is `tonumber(amount)`, or 10 for `tenth` and 25
/// for `quarter`; `nil` without one.
#[derive(Debug)]
struct Explode {
    /// The parameter passed as `amount`.
    amount: Source,
    /// The two mods, without `amount`.
    mods: Mods<2>,
}

/// `function(chance, _, amount, type) return explodeFunc(chance, amount, type, ...) end`.
const fn by_chance(tags: &'static [TagLit]) -> Explode {
    const FIELDS: TagTable = &[
        ("type", Upper("", Cap(3), "")),
        ("value", Param(First)),
        ("keyOfScaledMod", Str("value")),
    ];
    Explode {
        amount: Cap(2),
        mods: Mods([
            stat("ExplodeMod").list(field(Table(FIELDS))).tags(tags),
            flag("CanExplode"),
        ]),
    }
}

/// `function(amount, _, type) return explodeFunc(100, amount, type, ...) end`.
const fn always(tags: &'static [TagLit]) -> Explode {
    const FIELDS: TagTable = &[
        ("type", Upper("", Cap(2), "")),
        ("value", Field::Num(100.0)),
        ("keyOfScaledMod", Str("value")),
    ];
    Explode {
        amount: First,
        mods: Mods([
            stat("ExplodeMod").list(field(Table(FIELDS))).tags(tags),
            flag("CanExplode"),
        ]),
    }
}

/// `function(chance, _, amount) return explodeFunc(chance, amount, "randomElement", ...) end`.
const fn random_element(tags: &'static [TagLit]) -> Explode {
    const FIELDS: TagTable = &[
        ("type", Str("RandomElement")),
        ("value", Param(First)),
        ("keyOfScaledMod", Str("value")),
    ];
    Explode {
        amount: Cap(2),
        mods: Mods([
            stat("ExplodeMod").list(field(Table(FIELDS))).tags(tags),
            flag("CanExplode"),
        ]),
    }
}

impl SpecialHandler for Explode {
    fn apply(&self, args: &Args<'_>, cx: &mut HandlerCx<'_>) -> Result<ParseResult, HandlerError> {
        let amount = match self.amount {
            First => args.first(),
            Cap(n) => args.cap(n),
        };
        let amount = match amount {
            Arg::Number(number) => Some(number),
            Arg::Text(text) => tonumber(Scalar::String(text)).or(match text {
                b"tenth" => Some(10.0),
                b"quarter" => Some(25.0),
                _ => None,
            }),
            Arg::Nil => None,
        };
        let Some(amount) = amount else {
            return Ok(ParseResult {
                mods: None,
                extra: None,
            });
        };
        let mut got = self.mods.apply(args, cx)?;
        let Some(explode) = got.mods.as_mut().and_then(|mods| mods.first_mut()) else {
            return Err(HandlerError::Unrepresentable);
        };
        let before = mod_bytes(explode);
        let ModValue::Table(table) = &mut explode.value else {
            return Err(HandlerError::Unrepresentable);
        };
        (table.insert(TableKey::Str("amount".into()), ModValue::Number(amount)))
            .map_err(|_| HandlerError::Unrepresentable)?;
        cx.budget
            .reserve_bytes(mod_bytes(explode).saturating_sub(before))?;
        Ok(got)
    }
}

/// `function(_, word)`: `{ mod("HitsInvertEleResChance", "CHANCE", 100, { type =
/// "ActorCondition", actor = "enemy", var = firstToUpper(word) }) }` when `statusToEffectMap` has
/// `word`, `nil` otherwise.
fn inverted_resistances(
    args: &Args<'_>,
    cx: &mut HandlerCx<'_>,
) -> Result<ParseResult, HandlerError> {
    let word = match args.cap(1) {
        Arg::Text(word) => str::from_utf8(word).ok(),
        Arg::Number(_) | Arg::Nil => None,
    };
    if word
        .and_then(|word| cx.tables.status_effects.get(word))
        .is_none()
    {
        return Ok(ParseResult {
            mods: None,
            extra: None,
        });
    }
    Mods([stat("HitsInvertEleResChance")
        .chance(lit(100.0))
        .tag(table(&[ACTOR, ENEMY, ("var", Upper("", Cap(1), ""))]))])
    .apply(args, cx)
}

/// The three `ArmourDefense` mods of "defend with double armour": `MAX` 100 under `ArmourMax`,
/// `min(numChance / 100, 1) * 100` with `average`, `min(floor(numChance / 100), 1) * 100` with
/// `least`, each with its "Armour Mastery" source.
#[derive(Debug)]
struct DoubleArmour {
    /// The tags of the average mod.
    average: &'static [TagLit],
    /// The tags of the minimum mod.
    least: &'static [TagLit],
}

impl SpecialHandler for DoubleArmour {
    fn apply(&self, args: &Args<'_>, cx: &mut HandlerCx<'_>) -> Result<ParseResult, HandlerError> {
        let chance = args.first().to_number().ok_or(HandlerError::Lua)? / 100.0;
        let average = chance.min(1.0) * 100.0;
        let least = chance.floor().min(1.0) * 100.0;
        Mods([
            stat("ArmourDefense")
                .max(lit(100.0))
                .source("Armour Mastery: Max Calc")
                .tag(while_("ArmourMax")),
            stat("ArmourDefense")
                .max(lit(average))
                .source("Armour Mastery: Average Calc")
                .tags(self.average),
            stat("ArmourDefense")
                .max(lit(least))
                .source("Armour Mastery: Min Calc")
                .tags(self.least),
        ])
        .apply(args, cx)
    }
}

/// `function(_, ailment, num)`: `{ mod(firstToUpper(ailment:gsub("ing", "")) ..
/// "DurationBase", "OVERRIDE", num) }`.
fn base_duration(args: &Args<'_>, cx: &mut HandlerCx<'_>) -> Result<ParseResult, HandlerError> {
    let Arg::Text(ailment) = args.cap(1) else {
        return Err(HandlerError::Lua);
    };
    let ailment = str::from_utf8(ailment).map_err(|_| HandlerError::Unrepresentable)?;
    let ailment = ailment.replace("ing", "");
    let name = format!(
        "{}DurationBase",
        first_to_upper(Arg::Text(ailment.as_bytes()))?
    );
    named(&name, ModKind::Override, args.cap(2), Box::default(), cx)
}

/// PoB's `firstToUpper(x)`: a leading ASCII lowercase letter uppercased; raises on anything
/// but a string.
fn first_to_upper(text: Arg<'_>) -> Result<String, HandlerError> {
    let Arg::Text(text) = text else {
        return Err(HandlerError::Lua);
    };
    let mut text = str::from_utf8(text)
        .map_err(|_| HandlerError::Unrepresentable)?
        .to_owned();
    if let Some(first) = text.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    Ok(text)
}

/// The one mod `mod(name, kind, value, tags…)`, its name interned and the mod charged.
fn named(
    name: &str,
    kind: ModKind,
    value: Arg<'_>,
    tags: Box<[Tag]>,
    cx: &mut HandlerCx<'_>,
) -> Result<ParseResult, HandlerError> {
    let value = match value {
        Arg::Number(number) => ModValue::Number(number),
        Arg::Text(text) => ModValue::Str(
            str::from_utf8(text)
                .map_err(|_| HandlerError::Unrepresentable)?
                .into(),
        ),
        Arg::Nil => return Err(HandlerError::Unrepresentable),
    };
    let modifier = Modifier {
        name: ModName::intern(name, cx.budget)?,
        kind,
        value,
        flags: ModFlags::empty(),
        keyword_flags: KeywordFlags::empty(),
        source: None,
        tags,
        hidden_tags: HiddenTags::default(),
        source_slot: None,
    };
    cx.budget.reserve_bytes(mod_bytes(&modifier))?;
    Ok(ParseResult {
        mods: Some(vec![modifier]),
        extra: None,
    })
}

/// PoB's `parseLeechRateMod(resStr, numStr, modType, neg)`, called as
/// `function(_, resStr, numStr)`: `{ mod(combineToUpper(resStr) .. "LeechRate", modType, num) }`,
/// `num` negated when `neg`, for life, mana or energy shield; `nil` otherwise.
#[derive(Debug)]
struct LeechRate {
    /// `modType`, as the builder of the mod's type.
    of: fn(StatName, Num) -> Stat,
    /// `neg`.
    negate: bool,
}

impl SpecialHandler for LeechRate {
    fn apply(&self, args: &Args<'_>, cx: &mut HandlerCx<'_>) -> Result<ParseResult, HandlerError> {
        let Arg::Text(number) = args.cap(2) else {
            return Err(HandlerError::Lua);
        };
        let name = match args.cap(1) {
            Arg::Text(b"life") => Some("LifeLeechRate"),
            Arg::Text(b"mana") => Some("ManaLeechRate"),
            Arg::Text(b"energy shield") => Some("EnergyShieldLeechRate"),
            Arg::Text(_) | Arg::Number(_) | Arg::Nil => None,
        };
        let (Some(number), Some(name)) = (tonumber(Scalar::String(number)), name) else {
            return Ok(ParseResult {
                mods: None,
                extra: None,
            });
        };
        let value = if self.negate { -number } else { number };
        Mods([(self.of)(stat(name), lit(value))]).apply(args, cx)
    }
}

#[cfg(test)]
mod tests {
    use tc_core::RequestBudget;
    use tc_core::canon::{self, CanonValue};
    use tc_core::model::{ModKind, ModValue};
    use tc_data::ParserTables;

    use super::*;
    use crate::handlers::{GemData, bound_special};
    use crate::scan::Captured;
    use crate::testing::list_mod;

    fn leech(handler: &LeechRate, resource: &str, number: &str) -> ParseResult {
        let tables = ParserTables::default();
        let mut cx = HandlerCx {
            budget: &mut RequestBudget::default(),
            tables: &tables,
            gems: &GemData::default(),
        };
        let captures = [resource, number].map(|text| Captured::Text(text.as_bytes().into()));
        handler.apply(&Args::special(&captures), &mut cx).unwrap()
    }

    #[test]
    fn leech_rate_names_the_resource_and_signs_the_number_or_answers_nil() {
        let slower = LeechRate {
            of: StatName::inc,
            negate: true,
        };
        let less = LeechRate {
            of: StatName::more,
            negate: true,
        };
        let rate = |name, kind, value| list_mod(name, kind, ModValue::Number(value));
        let life = leech(&slower, "life", "10");
        assert_eq!(
            life.mods,
            Some(vec![rate("LifeLeechRate", ModKind::Inc, -10.0)])
        );
        let shield = leech(&less, "energy shield", "5");
        let want = rate("EnergyShieldLeechRate", ModKind::More, -5.0);
        assert_eq!(shield.mods, Some(vec![want]));
        let nil = ParseResult {
            mods: None,
            extra: None,
        };
        assert_eq!(leech(&slower, "rage", "10"), nil);
        assert_eq!(leech(&slower, "life and mana", "10"), nil);
    }

    #[test]
    fn leech_rate_names_mana_and_raises_on_a_number_that_is_no_text() {
        let faster = LeechRate {
            of: StatName::inc,
            negate: false,
        };
        let mana = list_mod("ManaLeechRate", ModKind::Inc, ModValue::Number(20.0));
        assert_eq!(leech(&faster, "mana", "20").mods, Some(vec![mana]));
        let tables = ParserTables::default();
        let mut cx = HandlerCx {
            budget: &mut RequestBudget::default(),
            tables: &tables,
            gems: &GemData::default(),
        };
        let captures = [Captured::Text(b"mana"[..].into()), Captured::Position(3)];
        let got = faster.apply(&Args::special(&captures), &mut cx);
        assert!(matches!(got, Err(HandlerError::Lua)));
    }

    /// The answer of `handler` for `captures`, with three skill types dumped.
    fn call(handler: &dyn SpecialHandler, captures: &[&str]) -> Option<Vec<Modifier>> {
        let mut tables = ParserTables::default();
        let skill_types = [("Spell".into(), 2), ("Cold".into(), 9), ("Fire".into(), 28)];
        tables
            .enums
            .insert("SkillType".into(), skill_types.into_iter().collect());
        let mut cx = HandlerCx {
            budget: &mut RequestBudget::default(),
            tables: &tables,
            gems: &GemData::default(),
        };
        let captures: Vec<_> = (captures.iter())
            .map(|text| Captured::Text(text.as_bytes().into()))
            .collect();
        handler
            .apply(&Args::special(&captures), &mut cx)
            .unwrap()
            .mods
    }

    /// PoB's mods, in the L1 corpus's JSON form.
    fn pob(json: &str) -> Option<Vec<Modifier>> {
        let CanonValue::Array(mods) = canon::decode(json.as_bytes()).unwrap() else {
            panic!("a list of mods");
        };
        Some(
            mods.iter()
                .map(|m| Modifier::try_from(m).unwrap())
                .collect(),
        )
    }

    #[test]
    fn inverted_resistances_tag_a_status_word_of_the_dumped_map_or_answer_nil() {
        let (_, tables) = crate::testing::load(&crate::testing::committed_files());
        let mut cx = HandlerCx {
            budget: &mut RequestBudget::default(),
            tables: &tables,
            gems: &GemData::default(),
        };
        let mut answer = |word: &str| {
            let captures = [Captured::Text(word.as_bytes().into())];
            inverted_resistances(&Args::special(&captures), &mut cx).unwrap()
        };
        let want = pob(
            r##"[{"flags":0,"keywordFlags":0,"name":"HitsInvertEleResChance","type":"CHANCE",
            "value":100,"#1":{"type":"ActorCondition","actor":"enemy","var":"Frozen"}}]"##,
        );
        assert_eq!(answer("frozen").mods, want);
        let nil = ParseResult {
            mods: None,
            extra: None,
        };
        assert_eq!(answer("burning"), nil);
    }

    #[test]
    fn explode_reads_the_amount_as_a_number_or_a_fraction_word() {
        static BURNING_KILLS: Explode = by_chance(&[BURNING]);
        let quarter = call(&BURNING_KILLS, &["18", "quarter", "fire"]);
        let want = pob(
            r##"[{"flags":0,"keywordFlags":0,"name":"ExplodeMod","type":"LIST",
            "value":{"type":"Fire","value":18,"amount":25,"keyOfScaledMod":"value"},
            "#1":{"type":"ActorCondition","actor":"enemy","var":"Burning"}},
            {"flags":0,"keywordFlags":0,"name":"CanExplode","type":"FLAG","value":true}]"##,
        );
        assert_eq!(quarter, want);
        let tenth = call(&BURNING_KILLS, &["18", "tenth", "fire"]).unwrap();
        let ModValue::Table(table) = &tenth[0].value else {
            panic!("ExplodeMod holds a table");
        };
        let amount = table.get(&TableKey::Str("amount".into()));
        assert_eq!(amount, Some(&ModValue::Number(10.0)));
        assert_eq!(call(&BURNING_KILLS, &["18", "half", "fire"]), None);
        static ALWAYS: Explode = always(&[]);
        let hundred = call(&ALWAYS, &["5", "physical"]);
        let want = pob(
            r#"[{"flags":0,"keywordFlags":0,"name":"ExplodeMod","type":"LIST",
            "value":{"type":"Physical","value":100,"amount":5,"keyOfScaledMod":"value"}},
            {"flags":0,"keywordFlags":0,"name":"CanExplode","type":"FLAG","value":true}]"#,
        );
        assert_eq!(hundred, want);
    }

    #[test]
    fn converts_and_base_duration_name_their_mod_from_the_captures() {
        let spells = bound_special(BINDINGS, "^(%a+) spells convert");
        let cold = call(spells, &["cold", "100", "fire", "chaos"]);
        let want = pob(
            r##"[{"flags":0,"keywordFlags":0,"name":"FireDamageConvertToChaos",
            "type":"BASE","value":"100","#1":{"skillType":2,"type":"SkillType"},
            "#2":{"skillType":9,"type":"SkillType"}}]"##,
        );
        assert_eq!(cold, want);
        let skills = bound_special(BINDINGS, "^(%a+) skills convert");
        let fire = call(skills, &["fire", "40", "cold", "lightning"]);
        let want = pob(
            r##"[{"flags":0,"keywordFlags":0,"name":"ColdDamageConvertToLightning",
            "type":"BASE","value":"40","#1":{"skillType":28,"type":"SkillType"}}]"##,
        );
        assert_eq!(fire, want);
        let bleed = call(&base_duration, &["bleeding", "1"]);
        let want = pob(r#"[{"flags":0,"keywordFlags":0,"name":"BleedDurationBase",
            "type":"OVERRIDE","value":"1"}]"#);
        assert_eq!(bleed, want);
        let poison = call(&base_duration, &["poison", "2"]).unwrap();
        assert_eq!(poison[0].name.to_pob(), "PoisonDurationBase");
    }

    #[test]
    fn double_armour_scales_the_average_and_floors_the_minimum_by_the_chance() {
        let double = bound_special(BINDINGS, "double armour");
        let quarter = call(double, &["25"]);
        let want = pob(
            r##"[{"#1":{"type":"Condition","var":"ArmourMax"},"flags":0,"keywordFlags":0,
            "name":"ArmourDefense","source":"Armour Mastery: Max Calc","type":"MAX","value":100},
            {"#1":{"type":"Condition","var":"ArmourAvg"},"flags":0,"keywordFlags":0,
            "name":"ArmourDefense","source":"Armour Mastery: Average Calc","type":"MAX",
            "value":25},
            {"#1":{"neg":true,"type":"Condition","var":"ArmourMax"},
            "#2":{"neg":true,"type":"Condition","var":"ArmourAvg"},"flags":0,"keywordFlags":0,
            "name":"ArmourDefense","source":"Armour Mastery: Min Calc","type":"MAX","value":0}]"##,
        );
        assert_eq!(quarter, want);
        let certain = call(double, &["150"]).unwrap();
        let values: Vec<_> = certain.iter().map(|m| m.value.clone()).collect();
        assert_eq!(values, [const { ModValue::Number(100.0) }; 3]);
        let recent = bound_special(BINDINGS, "double your armour");
        let capped = call(recent, &["10", "50"]).unwrap();
        let want = pob(
            r##"[{"#1":{"neg":true,"type":"Condition","var":"ArmourMax"},
            "#2":{"neg":true,"type":"Condition","var":"ArmourAvg"},
            "#3":{"limit":5,"type":"Multiplier","var":"BeenHitRecently"},"flags":0,
            "keywordFlags":0,"name":"ArmourDefense","source":"Armour Mastery: Min Calc",
            "type":"MAX","value":0}]"##,
        )
        .unwrap();
        assert_eq!(capped[2], want[0]);
        assert_eq!(capped[1].tags.len(), 2);
    }

    #[test]
    fn random_element_explode_names_its_type_and_reads_the_second_capture_as_amount() {
        let random = bound_special(BINDINGS, "random element");
        let got = call(random, &["20", "tenth"]);
        let want = pob(
            r##"[{"flags":0,"keywordFlags":0,"name":"ExplodeMod","type":"LIST",
            "value":{"type":"RandomElement","value":20,"amount":10,"keyOfScaledMod":"value"},
            "#1":{"type":"Condition","var":"UsingFlask"}},
            {"flags":0,"keywordFlags":0,"name":"CanExplode","type":"FLAG","value":true}]"##,
        );
        assert_eq!(got, want);
    }
}
