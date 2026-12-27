//! The "Amazon" to "Elementalist" sections of `specialModList`
//! (design note 0007 §7.4, M2-13).

// Behaviour reference: Modules/ModParser.lua specialModList, the Amazon to Elementalist sections
// (lines 2830-3115) @ 868135ae

use tc_core::model::{KeywordFlags, ModFlags};

use super::Binding;
use super::combinators::Field::{
    Arg, Bool, Div, List, Num, SkillType, Str, Strs, Times, ToNumber, Upper,
};
use super::combinators::Source::{Cap, First};
use super::combinators::{
    Mods, Stat, TagLit, cap, field, flag, lit, num, per, skill_type, stat, stat_upper, table,
    while_,
};

/// `{ type = "SkillType", skillType = SkillType.NonWeaponAttack, neg = true }`.
const WEAPON_ATTACK: TagLit = table(&[
    ("type", Str("SkillType")),
    ("skillType", SkillType("NonWeaponAttack")),
    ("neg", Bool(true)),
]);

/// The accuracy function's tags of the main-hand mods: the accuracy of weapon 1, then these.
const MAIN_HAND: &[TagLit] = &[WEAPON_ATTACK, while_("MainHandAttack")];

/// The accuracy function's tags of the off-hand mods: the accuracy of weapon 2, then these.
const OFF_HAND: &[TagLit] = &[WEAPON_ATTACK, while_("OffHandAttack")];

/// `{ type = "PercentStat", stat = "AccuracyOnWeapon 1", percent = num }`.
const MAIN_ACCURACY: TagLit = table(&[
    ("type", Str("PercentStat")),
    ("stat", Str("AccuracyOnWeapon 1")),
    ("percent", Arg(Cap(2))),
]);

/// `{ type = "PercentStat", stat = "AccuracyOnWeapon 2", percent = num }`.
const OFF_ACCURACY: TagLit = table(&[
    ("type", Str("PercentStat")),
    ("stat", Str("AccuracyOnWeapon 2")),
    ("percent", Arg(Cap(2))),
]);

const CHAIN_REMAINING: TagLit = table(&[("type", Str("PerStat")), ("stat", Str("ChainRemaining"))]);

const TRAVEL_RAMP: TagLit = table(&[
    ("type", Str("DistanceRamp")),
    (
        "ramp",
        List(&[List(&[Num(35.0), Num(0.0)]), List(&[Num(70.0), Num(1.0)])]),
    ),
]);

const HITS_AND_AILMENTS: KeywordFlags = KeywordFlags::HIT.union(KeywordFlags::AILMENT);

const CHECKS_HIGHEST: Stat = flag("ChecksHighestDamage");

const ALTERNATE_START: Mods<1> =
    Mods([stat("AlternateClassStart").list(field(Upper("", Cap(1), "")))]);

const EXTRA_EXPOSURE: Mods<1> = Mods([stat("ExtraExposure").base(num())]);

const BANNER_REGEN: Mods<1> = Mods([stat("LifeRegenPercent")
    .base(num())
    .tag(while_("AffectedByPlacedBanner"))
    .tags(&[per("BannerValour").tag()])
    .inside("ExtraAura")]);

pub(super) const BINDINGS: &[Binding] = &[
    Binding::special(
        "^gain additional critical hit chance equal to (%d+)%% of excess chance to hit with attacks$",
        "0079b0ffc8137008",
        &Mods([stat("CritChance")
            .base(field(Times(First, 0.01)))
            .tag(per("ExcessHitChance").tag())
            .tags(&[skill_type("Attack")])]),
    ),
    Binding::special(
        "^attacks using your weapons have added (%a+) damage equal to (%d+)%% of the accuracy rating on the weapon$",
        "81875fcfefc6d3e9",
        &Mods([
            stat_upper("", Cap(1), "Min")
                .base(lit(1.0))
                .flags(ModFlags::ATTACK)
                .tag(MAIN_ACCURACY)
                .tags(MAIN_HAND),
            stat_upper("", Cap(1), "Max")
                .base(lit(1.0))
                .flags(ModFlags::ATTACK)
                .tag(MAIN_ACCURACY)
                .tags(MAIN_HAND),
            stat_upper("", Cap(1), "Min")
                .base(lit(1.0))
                .flags(ModFlags::ATTACK)
                .tag(OFF_ACCURACY)
                .tags(OFF_HAND),
            stat_upper("", Cap(1), "Max")
                .base(lit(1.0))
                .flags(ModFlags::ATTACK)
                .tag(OFF_ACCURACY)
                .tags(OFF_HAND),
        ]),
    ),
    Binding::special(
        "^grants (%d+) passive skill points?$",
        "dd1fe2e9613c6179",
        &Mods([stat("ExtraPoints").base(num())]),
    ),
    Binding::special(
        "^can allocate passives from the (%a+)'s starting point$",
        "23318f3dbe88320c",
        &ALTERNATE_START,
    ),
    Binding::special(
        "^can allocate passive skills from the (%a+)'s starting point$",
        "06b7f2eb024cbbcd",
        &ALTERNATE_START,
    ),
    Binding::special(
        "^projectiles gain damage as they travel farther, dealing up to (%d+)%% increased damage with hits to targets$",
        "bde42a8c8c5a5e8e",
        &Mods([stat("Damage")
            .inc(num())
            .flags(ModFlags::HIT.union(ModFlags::PROJECTILE))
            .tag(TRAVEL_RAMP)]),
    ),
    Binding::special(
        "^poison you inflict with critical hits deals (%d+)%% more damage$",
        "8df23d7eb98264d9",
        &Mods([stat("Damage")
            .more(num())
            .keyword(KeywordFlags::POISON)
            .tag(while_("CriticalStrike"))]),
    ),
    Binding::special(
        "^(%d+)%% more damage while there is at most one rare or unique enemy nearby$",
        "569903a6ef8dab5a",
        &Mods([stat("Damage")
            .more(num())
            .tag(while_("AtMostOneNearbyRareOrUniqueEnemy"))]),
    ),
    Binding::special(
        "^(%d+)%% reduced damage taken while there are at least two rare or unique enemies nearby$",
        "44b0438dacb599db",
        &Mods([stat("DamageTaken").inc(num().neg()).tag(table(&[
            ("type", Str("MultiplierThreshold")),
            ("var", Str("NearbyRareOrUniqueEnemies")),
            ("threshold", Num(2.0)),
        ]))]),
    ),
    Binding::special(
        "^cannot be stunned while you have at least (%d+) rage$",
        "0603af116976eb55",
        &Mods([flag("StunImmune").tag(table(&[
            ("type", Str("MultiplierThreshold")),
            ("var", Str("Rage")),
            ("threshold", Arg(First)),
        ]))]),
    ),
    Binding::special(
        "^lose ([%d%.]+)%% of life per second per rage while you are not losing rage$",
        "8ff61bf9337fa326",
        &Mods([stat("LifeDegen")
            .base(lit(1.0))
            .tag(table(&[
                ("type", Str("PercentStat")),
                ("stat", Str("Life")),
                ("percent", Arg(First)),
            ]))
            .tags(&[per("RageEffect").tag()])]),
    ),
    Binding::special(
        "^if you've warcried recently, you and nearby allies have (%d+)%% increased attack speed$",
        "37d6b8880fc26c64",
        &Mods([stat("Speed")
            .inc(num())
            .flags(ModFlags::ATTACK)
            .inside_with("ExtraAura", &[while_("UsedWarcryRecently")])]),
    ),
    Binding::special(
        "^gain (%d+)%% increased armour per (%d+) power for 8 seconds when you warcry, up to a maximum of (%d+)%%$",
        "f579ed486f560c5d",
        &Mods([stat("Armour")
            .inc(num())
            .tag(
                per("WarcryPower")
                    .div(ToNumber(Cap(2)))
                    .global_limit(ToNumber(Cap(3)), "WarningCall")
                    .tag(),
            )
            .tags(&[while_("UsedWarcryInPast8Seconds")])]),
    ),
    Binding::special(
        "^exerted attacks deal (%d+)%% more attack damage if a warcry sacrificed rage recently$",
        "ae0fd3bee2f15846",
        &Mods([stat("ExertAttackIncrease")
            .more(num())
            .flags(ModFlags::ATTACK)]),
    ),
    Binding::special(
        "^deal (%d+)%% less damage$",
        "454fc6266a4b7ab2",
        &Mods([stat("Damage").more(num().neg())]),
    ),
    Binding::special(
        "^gain additional maximum life equal to (%d+)%% of the (i?t?e?m? ?)energy shield on equipped body armour$",
        "b1ab3572ded3f7c9",
        &Mods([stat("Life").base(lit(1.0)).tag(table(&[
            ("type", Str("PercentStat")),
            ("stat", Str("EnergyShieldOnBody Armour")),
            ("percent", Arg(First)),
        ]))]),
    ),
    Binding::special(
        "^(%d+)%% of life loss from hits is prevented, then that much life is lost over 4 seconds instead$",
        "83784a7e823b3cae",
        &Mods([stat("LifeLossPrevented").base(num())]),
    ),
    Binding::special(
        "^you have (%d+) fortification$",
        "ffea67823c6e815f",
        &Mods([stat("MinimumFortification").base(num())]),
    ),
    Binding::special(
        "^if you've impaled an enemy recently, you and nearby allies have %+(%d+) to armour$",
        "39968d341344bab8",
        &Mods([stat("Armour")
            .base(num())
            .inside_with("ExtraAura", &[while_("ImpaledRecently")])]),
    ),
    Binding::special(
        "^you and allies affected by your placed banners regenerate ([%d%.]+)%% of life per second for each stage$",
        "03a5168a58b96a9a",
        &BANNER_REGEN,
    ),
    Binding::special(
        "^you and allies near your banner regenerate ([%d%.]+)%% of life per second for each valour consumed for that banner$",
        "88e7e809a8e84d26",
        &BANNER_REGEN,
    ),
    Binding::special(
        "^enemies near your totems take (%d+)%% increased physical and fire damage$",
        "197293ff2a8e82cb",
        &Mods([
            stat("PhysicalDamageTaken")
                .inc(num())
                .inside("EnemyModifier"),
            stat("FireDamageTaken").inc(num()).inside("EnemyModifier"),
        ]),
    ),
    Binding::special(
        "^every (%d+) seconds, gain (%d+)%% of physical damage as extra fire damage for (%d+) seconds$",
        "4f4bd01fe0cec390",
        &Mods([stat("PhysicalDamageGainAsFire")
            .base(field(ToNumber(Cap(2))))
            .tag(while_("NgamahuFlamesAdvance"))]),
    ),
    Binding::special(
        "^(%d+)%% more damage for each endurance charge lost recently, up to (%d+)%%$",
        "c3b21777f0bfcdb9",
        &Mods([stat("Damage").more(num()).tag(
            per("EnduranceChargesLostRecently")
                .limit(ToNumber(Cap(2)))
                .limit_total()
                .tag(),
        )]),
    ),
    Binding::special(
        "^(%d+)%% more damage if you've lost an endurance charge in the past 8 seconds$",
        "fbb0a446d623dd88",
        &Mods([stat("Damage")
            .more(num())
            .tag(while_("LostEnduranceChargeInPast8Sec"))]),
    ),
    Binding::special(
        "^enemies in your presence are slowed by (%d+)%%$",
        "c08d96541d3a7e89",
        &Mods([stat("ActionSpeed")
            .inc(field(Times(First, -1.0)))
            .inside_with("EnemyModifier", &[while_("EnemyInPresence")])]),
    ),
    Binding::special(
        "^gain %+(%d+) life when you hit a bleeding enemy$",
        "0dd3dfb1aaa8dfa7",
        &Mods([stat("LifeOnHit")
            .base(num())
            .flags(ModFlags::HIT)
            .tag(table(&[
                ("type", Str("ActorCondition")),
                ("actor", Str("enemy")),
                ("var", Str("Bleeding")),
            ]))]),
    ),
    Binding::special(
        "^(%d+)%% increased blink arrow and mirror arrow cooldown recovery speed$",
        "e3fe26a596c19eb1",
        &Mods([stat("CooldownRecovery").inc(num()).tag(table(&[
            ("type", Str("SkillName")),
            ("skillNameList", Strs(&["Blink Arrow", "Mirror Arrow"])),
            ("includeTransfigured", Bool(true)),
        ]))]),
    ),
    Binding::special(
        "^projectiles deal (%d+)%% more damage for each remaining chain$",
        "e62011a0bbbde97a",
        &Mods([stat("Damage")
            .more(num())
            .flags(ModFlags::PROJECTILE)
            .tag(CHAIN_REMAINING)]),
    ),
    Binding::special(
        "^projectiles deal (%d+)%% increased damage with hits and ailments for each remaining chain$",
        "fd66d0fc4eab1e73",
        &Mods([stat("Damage")
            .inc(num())
            .keyword(HITS_AND_AILMENTS)
            .tag(CHAIN_REMAINING)
            .tags(&[skill_type("Projectile")])]),
    ),
    Binding::special(
        "^projectiles deal (%d+)%% increased damage for each remaining chain$",
        "f6d26f3abf158cef",
        &Mods([stat("Damage")
            .inc(num())
            .flags(ModFlags::PROJECTILE)
            .tag(CHAIN_REMAINING)]),
    ),
    Binding::special(
        "^projectiles gain damage as they travel farther, dealing up to (%d+)%% more damage with hits and ailments$",
        "db8d4a12083600e8",
        &Mods([stat("Damage")
            .more(num())
            .keyword(HITS_AND_AILMENTS)
            .tag(TRAVEL_RAMP)]),
    ),
    Binding::special(
        "^(%d+)%% increased mirage archer duration$",
        "4249ebc1bbc16c4c",
        &Mods([stat("MirageArcherDuration").inc(num())]),
    ),
    Binding::special(
        "^([%-%+]%d+) to maximum number of summoned mirage archers$",
        "8314a8e5c3884ae7",
        &Mods([stat("MirageArcherMaxCount").base(num())]),
    ),
    Binding::special(
        "^([%-%+]%d+) to maximum number of sacred wisps$",
        "16eba62a97adeeab",
        &Mods([stat("SacredWispsMaxCount").base(num())]),
    ),
    Binding::special(
        "^projectiles deal (%d+)%% more hit damage to targets in the first ([%d%.]+) metres of their movement, scaling [du][op]w?n? with distance travelled to reach (%d+)%% after ([%d%.]+) metres$",
        "a3dbac0a116f8587",
        &Mods([stat("Damage")
            .more(lit(100.0))
            .flags(ModFlags::HIT.union(ModFlags::PROJECTILE))
            .tag(table(&[
                ("type", Str("DistanceRamp")),
                (
                    "ramp",
                    List(&[
                        List(&[Times(Cap(2), 10.0), Div(First, 100.0)]),
                        List(&[Times(Cap(4), 10.0), Div(Cap(3), 100.0)]),
                    ]),
                ),
            ]))]),
    ),
    Binding::special(
        "^benefits from consuming (%a+) charges for your skills have (%d+)%% chance to be doubled$",
        "c118a05f5171a7d7",
        &Mods([stat_upper("Multiplier:Consumed", Cap(1), "ChargeEffect").base(cap(2))]),
    ),
    Binding::special(
        "^companions gain added attack damage equal to (%d+)%% of your main hand weapon's damage$",
        "b87f17dc5b1e3018",
        &Mods([
            flag("GainMainHandDmgFromParent")
                .inside_with("MinionModifier", &[skill_type("CreatesCompanion")]),
            stat("Multiplier:MainHandDamageToAllies").base(num()),
        ]),
    ),
    Binding::special(
        "^(%d+)%% of your current energy shield is added to your armour for determining your physical damage reduction from armour$",
        "908382637d7c8e6e",
        &Mods([stat("EnergyShieldAppliesToPhysicalDamageTaken").base(num())]),
    ),
    Binding::special(
        "^gain (%d+)%% increased area of effect for %d+ seconds$",
        "497c42c1526e2b90",
        &Mods([stat("AreaOfEffect")
            .inc(num())
            .tag(while_("PendulumOfDestructionAreaOfEffect"))]),
    ),
    Binding::special(
        "^gain (%d+)%% increased elemental damage for %d+ seconds$",
        "be04aaaf32a0d9e9",
        &Mods([stat("ElementalDamage")
            .inc(num())
            .tag(while_("PendulumOfDestructionElementalDamage"))]),
    ),
    Binding::special(
        "^for each element you've been hit by damage of recently, (%d+)%% increased damage of that element$",
        "07925723337b9dc0",
        &Mods([
            stat("FireDamage")
                .inc(num())
                .tag(while_("HitByFireDamageRecently")),
            stat("ColdDamage")
                .inc(num())
                .tag(while_("HitByColdDamageRecently")),
            stat("LightningDamage")
                .inc(num())
                .tag(while_("HitByLightningDamageRecently")),
        ]),
    ),
    Binding::special(
        "^for each element you've been hit by damage of recently, (%d+)%% reduced damage taken of that element$",
        "9a191c2501b03e57",
        &Mods([
            stat("FireDamageTaken")
                .inc(num().neg())
                .tag(while_("HitByFireDamageRecently")),
            stat("ColdDamageTaken")
                .inc(num().neg())
                .tag(while_("HitByColdDamageRecently")),
            stat("LightningDamageTaken")
                .inc(num().neg())
                .tag(while_("HitByLightningDamageRecently")),
        ]),
    ),
    Binding::special(
        "^(%d+)%% increased area of effect while you don't have convergence$",
        "398424ba7f46d752",
        &Mods([stat("AreaOfEffect").inc(num()).tag(table(&[
            ("type", Str("Condition")),
            ("neg", Bool(true)),
            ("var", Str("Convergence")),
        ]))]),
    ),
    Binding::special(
        "^exposure you inflict applies an extra (%-?%d+)%% to the affected resistance$",
        "008113ea3f6b3fce",
        &Mods([stat("ExtraExposure").base(num().neg())]),
    ),
    Binding::special(
        "^exposure you inflict lowers the affected resistance by an additional (%-?%d+)%%$",
        "c8be110df18f9723",
        &EXTRA_EXPOSURE,
    ),
    Binding::special(
        "^exposure you inflict lowers resistances by an additional (%-?%d+)%%$",
        "761989b83b4ffc44",
        &EXTRA_EXPOSURE,
    ),
    Binding::special(
        "^(%d+)%% increased golem damage per summoned golem$",
        "3522f27ef28d27e4",
        &Mods([stat("Damage").inc(num()).inside_with(
            "MinionModifier",
            &[
                skill_type("Golem"),
                table(&[("type", Str("PerStat")), ("stat", Str("ActiveGolemLimit"))]),
            ],
        )]),
    ),
    Binding::special(
        "^shocks from your hits always increase damage taken by at least (%d+)%%$",
        "4d72c3a8f4f1258b",
        &Mods([stat("ShockMinimum").base(num())]),
    ),
    Binding::special(
        "^chills from your hits always reduce action speed by at least (%d+)%%$",
        "263902b58c438c5d",
        &Mods([stat("ChillBase").base(num())]),
    ),
    Binding::special(
        "^(%d+)%% more damage with ignites you inflict with hits for which the highest damage type is fire$",
        "1741f50ea3534272",
        &Mods([
            stat("Damage")
                .more(num())
                .keyword(KeywordFlags::IGNITE)
                .tag(while_("FireIsHighestDamageType")),
            CHECKS_HIGHEST,
        ]),
    ),
    Binding::special(
        "^(%d+)%% more effect of cold ailments you inflict with hits for which the highest damage type is cold$",
        "700e43dd1c5ac772",
        &Mods([
            stat("EnemyChillMagnitude")
                .more(num())
                .tag(while_("ColdIsHighestDamageType")),
            CHECKS_HIGHEST,
        ]),
    ),
    Binding::special(
        "^(%d+)%% more effect of lightning ailments you inflict with hits if the highest damage type is lightning$",
        "d73bde7b84cd185b",
        &Mods([
            stat("EnemyShockMagnitude")
                .more(num())
                .tag(while_("LightningIsHighestDamageType")),
            CHECKS_HIGHEST,
        ]),
    ),
    Binding::special(
        "^your chills can reduce action speed by up to a maximum of (%d+)%%$",
        "c823c1e2fc59e8b6",
        &Mods([stat("ChillMax").override_(num())]),
    ),
    Binding::special(
        "^all damage ?w?i?t?h? ?h?i?t?s? can (%a+)$",
        "da156f6a7c1d2d06",
        &Mods([stat_upper("Can", Cap(1), "").flag()]),
    ),
];
