//! The "Three Dragons" to "Warrior - Smith of Kitava" sections of `specialModList`
//! (design note 0007 §7.4, M2-14).

// Behaviour reference: Modules/ModParser.lua specialModList (lines 3268, 3320) @ 868135ae

use super::Binding;
use super::combinators::{Mods, num, stat};

pub(super) const BINDINGS: &[Binding] = &[
    Binding::special(
        "^(%d+) passive skill points become weapon set skill points$",
        "c27b5d63cbf08bde",
        &Mods([stat("PassivePointsToWeaponSetPoints").base(num())]),
    ),
    Binding::special(
        "^(%d+)%% of evasion rating also grants elemental damage reduction$",
        "27fe99bba47f6de1",
        &Mods([
            stat("EvasionAppliesToFireDamageTaken").base(num()),
            stat("EvasionAppliesToColdDamageTaken").base(num()),
            stat("EvasionAppliesToLightningDamageTaken").base(num()),
        ]),
    ),
];
