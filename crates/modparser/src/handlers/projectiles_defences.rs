//! The "Projectiles" to "Defences" sections of `specialModList`
//! (design note 0007 §7.4, M2-22).

// Behaviour reference: Modules/ModParser.lua specialModList (lines 4950, 4955, 4958, 5021, 5023,
// 5024, 5039, 5098, 5100, 5118, 5163, 5369, 5372, 5395, 5456, 5473, 5474) @ 868135ae

use tc_core::model::ModFlags;

use super::Binding;
use super::combinators::Field::{Arg, Str};
use super::combinators::Source::{Cap, First};
use super::combinators::{Mods, flag, lit, num, skill_type, stat, stat_upper, table, while_};

pub(super) const BINDINGS: &[Binding] = &[
    Binding::special(
        "^%+(%d+)%% surpassing chance to fire an additional projectile$",
        "664a8d74a5e98b8c",
        &Mods([stat("SurpassingProjectileChance").base(num())]),
    ),
    Binding::special(
        "^(%d+)%% increased bonuses gained from equipped quiver$",
        "84737ad14ab22e96",
        &Mods([stat("EffectOfBonusesFromQuiver").inc(num())]),
    ),
    Binding::special(
        "^(%d+)%% less bonuses gained from equipped wand$",
        "5cc65a4e2d0a036f",
        &Mods([stat("EffectOfBonusesFromWand").more(num().neg())]),
    ),
    Binding::special(
        "^(%d+)%% reduced bonuses gained from equipped focus$",
        "1a6705b76909b3da",
        &Mods([stat("EffectOfBonusesFromFocus").inc(num().neg())]),
    ),
    Binding::special(
        "^gain (%d+) life on dealing an opening blow$",
        "822a45fcc48e9695",
        &Mods([stat("LifeOnHit")
            .base(num())
            .flags(ModFlags::HIT)
            .tag(while_("OpeningBlow"))]),
    ),
    Binding::special(
        "^recover (%d+) life when you block$",
        "3985c003a166deb6",
        &Mods([stat("LifeOnBlock").base(num())]),
    ),
    Binding::special(
        "^(%d+)%% increased maximum life, mana and energy shield$",
        "2c166c681616c95c",
        &Mods([
            stat("Life").inc(num()),
            stat("Mana").inc(num()),
            stat("EnergyShield").inc(num()),
        ]),
    ),
    Binding::special(
        "^(%d+)%% of damage from hits is taken from your nearest totem's life before you$",
        "1e798b939b54677b",
        &Mods([stat("TakenFromTotemsBeforeYou")
            .base(num())
            .tag(while_("HaveTotem"))]),
    ),
    Binding::special(
        "^(%d+)%% of damage from hits is taken from your damageable companion's life before you$",
        "a2a5ed0e370af29c",
        &Mods([stat("TakenFromCompanionBeforeYou").base(num())]),
    ),
    Binding::special(
        "^(%d+)%% chance for spell skills to fire 2 additional projectiles$",
        "a72d3cd77b7b45b7",
        &Mods([stat("TwoAdditionalProjectilesChance")
            .base(num())
            .flags(ModFlags::SPELL)]),
    ),
    Binding::special(
        "^recover (%d+)%% of ?m?a?x?i?m?u?m? life on kill$",
        "385866491ad9513b",
        &Mods([stat("LifeOnKill").base(lit(1.0)).tag(table(&[
            ("type", Str("PercentStat")),
            ("stat", Str("Life")),
            ("percent", Arg(First)),
        ]))]),
    ),
    Binding::special(
        "^recover (%d+)%% of ?m?a?x?i?m?u?m? mana on kill$",
        "176746f1c3a94ac8",
        &Mods([stat("ManaOnKill").base(lit(1.0)).tag(table(&[
            ("type", Str("PercentStat")),
            ("stat", Str("Mana")),
            ("percent", Arg(First)),
        ]))]),
    ),
    Binding::special(
        "^add (%d+)%% of maximum energy shield to your (%a+) threshold$",
        "6a3ae8c9e7ed393e",
        &Mods([stat_upper("", Cap(2), "Threshold")
            .base(lit(1.0))
            .tag(table(&[
                ("type", Str("PercentStat")),
                ("stat", Str("EnergyShield")),
                ("percent", Arg(First)),
            ]))]),
    ),
    Binding::special(
        "^gain additional stun threshold equal to (%d+)%% of (i?t?e?m? ?)armour on equipped armour items$",
        "7f90d23c4e7dfdb6",
        &Mods([
            stat("StunThreshold").base(lit(1.0)).tag(table(&[
                ("type", Str("PercentStat")),
                ("stat", Str("ArmourOnHelmet")),
                ("percent", Arg(First)),
            ])),
            stat("StunThreshold").base(lit(1.0)).tag(table(&[
                ("type", Str("PercentStat")),
                ("stat", Str("ArmourOnGloves")),
                ("percent", Arg(First)),
            ])),
            stat("StunThreshold").base(lit(1.0)).tag(table(&[
                ("type", Str("PercentStat")),
                ("stat", Str("ArmourOnBoots")),
                ("percent", Arg(First)),
            ])),
            stat("StunThreshold").base(lit(1.0)).tag(table(&[
                ("type", Str("PercentStat")),
                ("stat", Str("ArmourOnBody Armour")),
                ("percent", Arg(First)),
            ])),
        ]),
    ),
    Binding::special(
        "^stun threshold is based on (%d+)%% of your energy shield instead of life$",
        "3ff1f4c085cdd349",
        &Mods([
            flag("StunThresholdBasedOnEnergyShieldInsteadOfLife"),
            stat("StunThresholdEnergyShieldPercent").base(num()),
        ]),
    ),
    Binding::special(
        "^loads? (%d+) additional bolts?$",
        "cd714600294f9c7e",
        &Mods([stat("CrossbowBoltCount")
            .base(num())
            .flags(ModFlags::CROSSBOW)
            .tag(skill_type("CrossbowSkill"))]),
    ),
    Binding::special(
        "^grenades have (%d+)%% chance to activate a second time$",
        "150686cf18fcf37a",
        &Mods([stat("GrenadeActivateTwice")
            .base(num())
            .tag(skill_type("Grenade"))]),
    ),
];
