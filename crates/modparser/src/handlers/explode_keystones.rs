//! The "Explode mods" to "Legacy support" sections of `specialModList`
//! (design note 0007 §7.4, M2-11).

// Behaviour reference: Modules/ModParser.lua specialModList (lines 2401, 2440, 2493, 2577, 2593,
// 2615, 2633, 2641, 2652, 2653, 2672) @ 868135ae

use super::Binding;
use super::combinators::Field::{Arg, Str};
use super::combinators::Source::{Cap, First};
use super::combinators::{Mods, global, lit, num, stat, stat_upper, table, while_};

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
        "^take (%d+)%% less damage from hits while dodge rolling$",
        "dea7f5b91428da6c",
        &Mods([stat("DamageTakenWhenHit")
            .more(num().neg())
            .tag(while_("InDodgeRoll"))]),
    ),
    Binding::special(
        "^(%d+)%% increased blind effect$",
        "fb35825d3b07cb57",
        &Mods([stat("BlindEffect").inc(num()).inside("EnemyModifier")]),
    ),
    Binding::special(
        "^%+?(%d+)%% of armour also applies to (%a+) damage$",
        "e5f6df0428e451dd",
        &Mods([stat_upper("ArmourAppliesTo", Cap(2), "DamageTaken").base(num())]),
    ),
    Binding::special(
        "^gain armour equal to (%d+)%% of total strength requirements of equipped boots, gloves and helmet$",
        "81993890a9db49c8",
        &Mods([
            stat("Armour").base(lit(1.0)).tag(table(&[
                ("type", Str("PercentStat")),
                ("stat", Str("StrRequirementsOnBoots")),
                ("percent", Arg(First)),
            ])),
            stat("Armour").base(lit(1.0)).tag(table(&[
                ("type", Str("PercentStat")),
                ("stat", Str("StrRequirementsOnGloves")),
                ("percent", Arg(First)),
            ])),
            stat("Armour").base(lit(1.0)).tag(table(&[
                ("type", Str("PercentStat")),
                ("stat", Str("StrRequirementsOnHelmet")),
                ("percent", Arg(First)),
            ])),
        ]),
    ),
];
