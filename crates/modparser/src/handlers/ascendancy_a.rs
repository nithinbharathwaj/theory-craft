//! The "Amazon" to "Elementalist" sections of `specialModList`
//! (design note 0007 §7.4, M2-13).

// Behaviour reference: Modules/ModParser.lua specialModList (lines 2834, 2835, 2844, 2846, 2929,
// 2934, 2980, 3001, 3004, 3008, 3013, 3035) @ 868135ae

use tc_core::model::ModFlags;

use super::Binding;
use super::combinators::Field::{Arg, Bool, Div, List, SkillType, Str, Times, Upper};
use super::combinators::Source::{Cap, First};
use super::combinators::{
    Mods, TagLit, cap, field, flag, lit, num, skill_type, stat, stat_upper, table, while_,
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

pub(super) const BINDINGS: &[Binding] = &[
    Binding::special(
        "^grants (%d+) passive skill points?$",
        "dd1fe2e9613c6179",
        &Mods([stat("ExtraPoints").base(num())]),
    ),
    Binding::special(
        "^(%d+)%% of life loss from hits is prevented, then that much life is lost over 4 seconds instead$",
        "83784a7e823b3cae",
        &Mods([stat("LifeLossPrevented").base(num())]),
    ),
    Binding::special(
        "^(%d+)%% of your current energy shield is added to your armour for determining your physical damage reduction from armour$",
        "908382637d7c8e6e",
        &Mods([stat("EnergyShieldAppliesToPhysicalDamageTaken").base(num())]),
    ),
    Binding::special(
        "^exposure you inflict lowers resistances by an additional (%-?%d+)%%$",
        "761989b83b4ffc44",
        &Mods([stat("ExtraExposure").base(num())]),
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
        "^gain additional critical hit chance equal to (%d+)%% of excess chance to hit with attacks$",
        "0079b0ffc8137008",
        &Mods([stat("CritChance")
            .base(field(Times(First, 0.01)))
            .tag(table(&[
                ("type", Str("Multiplier")),
                ("var", Str("ExcessHitChance")),
            ]))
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
        "^can allocate passive skills from the (%a+)'s starting point$",
        "06b7f2eb024cbbcd",
        &Mods([stat("AlternateClassStart").list(field(Upper("", Cap(1), "")))]),
    ),
    Binding::special(
        "^enemies in your presence are slowed by (%d+)%%$",
        "c08d96541d3a7e89",
        &Mods([stat("ActionSpeed")
            .inc(field(Times(First, -1.0)))
            .inside_with("EnemyModifier", &[while_("EnemyInPresence")])]),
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
];
