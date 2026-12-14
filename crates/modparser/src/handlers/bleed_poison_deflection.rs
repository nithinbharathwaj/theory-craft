//! The "Bleed" to "Suppression / deflection" sections of `specialModList`
//! (design note 0007 §7.4, M2-19).

// Behaviour reference: Modules/ModParser.lua specialModList (lines 4147, 4229, 4254, 4255, 4256) @ 868135ae

use super::Binding;
use super::combinators::{Mods, num, stat};

pub(super) const BINDINGS: &[Binding] = &[
    Binding::special(
        "^bleeding you inflict deals damage (%d+)%% faster$",
        "2565b0fb58d3cf70",
        &Mods([stat("BleedFaster").inc(num())]),
    ),
    Binding::special(
        "^poisons you inflict deal damage (%d+)%% faster$",
        "37511ccaa4059f40",
        &Mods([stat("PoisonFaster").inc(num())]),
    ),
    Binding::special(
        "^gain deflection rating equal to (%d+)%% of evasion rating$",
        "4cd1a0b55b83f8fb",
        &Mods([stat("EvasionGainAsDeflection").base(num())]),
    ),
    Binding::special(
        "^gain deflection rating equal to (%d+)%% of armour$",
        "5f45362e1d1bfacc",
        &Mods([stat("ArmourGainAsDeflection").base(num())]),
    ),
    Binding::special(
        "^prevent %+(%d+)%% of damage from deflected hits$",
        "4b3f82d27c59e938",
        &Mods([stat("DeflectEffect").base(num())]),
    ),
];
