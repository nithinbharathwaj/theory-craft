//! The "Explode mods" to "Legacy support" sections of `specialModList`
//! (design note 0007 §7.4, M2-11).

// Behaviour reference: Modules/ModParser.lua specialModList (lines 2493, 2577, 2593, 2615, 2633, 2652, 2653) @ 868135ae

use super::Binding;
use super::combinators::{Mods, global, num, stat};

pub(super) const BINDINGS: &[Binding] = &[
    Binding::special(
        "^convert (%d+)%% of maximum energy shield to maximum mana$",
        "e066573662023f9a",
        &Mods([stat("EnergyShieldConvertToMana").base(num())]),
    ),
    Binding::special(
        "^you take (%d+)%% of damage from blocked hits$",
        "a5c3fcee9e1b781a",
        &Mods([stat("BlockEffect").base(num())]),
    ),
    Binding::special(
        "^(%d+)%% of damage taken bypasses energy shield$",
        "d174a6e077faf63d",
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
        "0fef28fa6bae3986",
        &Mods([stat("EnergyShield").inc(num()).tag(global())]),
    ),
    Binding::special(
        "^%+?(%d+)%% of armour (a?l?s?o? ?)applies to elemental damage$",
        "1fd97ca1a2f82ba1",
        &Mods([
            stat("ArmourAppliesToFireDamageTaken").base(num()),
            stat("ArmourAppliesToColdDamageTaken").base(num()),
            stat("ArmourAppliesToLightningDamageTaken").base(num()),
        ]),
    ),
    Binding::special(
        "^using a mana flask grants guard equal to (%d+)%% of flask's recovery amount for 4 seconds$",
        "31a8eb57362f78c1",
        &Mods([stat("GuardFromManaFlaskRecovery").base(num())]),
    ),
    Binding::special(
        "^life flasks applied to you grant guard for 4 seconds equal to (%d+)%% of the life recovery they apply$",
        "16a386e0969a8bb8",
        &Mods([stat("GuardFromLifeFlaskRecovery").base(num())]),
    ),
];
