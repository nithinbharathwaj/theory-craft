//! The "Bleed" to "Suppression / deflection" sections of `specialModList`
//! (design note 0007 §7.4, M2-19).

// Behaviour reference: Modules/ModParser.lua specialModList (lines 4147, 4166, 4229, 4254, 4255,
// 4256) @ 868135ae

use super::Binding;
use super::combinators::Source::Cap;
use super::combinators::{Mods, num, stat, stat_upper};

pub(super) const BINDINGS: &[Binding] = &[
    Binding::special(
        "^bleeding you inflict deals damage (%d+)%% faster$",
        "e39aef6b0ac0699e",
        &Mods([stat("BleedFaster").inc(num())]),
    ),
    Binding::special(
        "^(%a+) damage also contributes to bleeding magnitude$",
        "fabaf830c431ae0e",
        &Mods([stat_upper("", Cap(1), "CanBleed").flag()]),
    ),
    Binding::special(
        "^poisons you inflict deal damage (%d+)%% faster$",
        "c554ca561042e7f4",
        &Mods([stat("PoisonFaster").inc(num())]),
    ),
    Binding::special(
        "^gain deflection rating equal to (%d+)%% of evasion rating$",
        "a87cd75a743daeaf",
        &Mods([stat("EvasionGainAsDeflection").base(num())]),
    ),
    Binding::special(
        "^gain deflection rating equal to (%d+)%% of armour$",
        "125b699dfc35361f",
        &Mods([stat("ArmourGainAsDeflection").base(num())]),
    ),
    Binding::special(
        "^prevent %+(%d+)%% of damage from deflected hits$",
        "6a468c33b36d4f44",
        &Mods([stat("DeflectEffect").base(num())]),
    ),
];
