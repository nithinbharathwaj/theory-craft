//! The "Three Dragons" to "Warrior - Smith of Kitava" sections of `specialModList`
//! (design note 0007 §7.4, M2-14).

// Behaviour reference: Modules/ModParser.lua specialModList (lines 3268, 3320) @ 868135ae

use super::Binding;
use super::combinators::{Mods, num, stat};

pub(super) const BINDINGS: &[Binding] = &[
    Binding::special(
        "^(%d+) passive skill points become weapon set skill points$",
        "d221ba306172c84d",
        &Mods([stat("PassivePointsToWeaponSetPoints").base(num())]),
    ),
    Binding::special(
        "^(%d+)%% of evasion rating also grants elemental damage reduction$",
        "1ca3400cbaaff3e1",
        &Mods([
            stat("EvasionAppliesToFireDamageTaken").base(num()),
            stat("EvasionAppliesToColdDamageTaken").base(num()),
            stat("EvasionAppliesToLightningDamageTaken").base(num()),
        ]),
    ),
];
