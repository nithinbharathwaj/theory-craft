//! The "Traps, Mines" to "Minions" sections of `specialModList`
//! (design note 0007 §7.4, M2-21).

// Behaviour reference: Modules/ModParser.lua specialModList (lines 4761, 4762, 4768) @ 868135ae

use super::Binding;
use super::combinators::{Mods, num, stat};

pub(super) const BINDINGS: &[Binding] = &[
    Binding::special(
        "^totems gain %+(%d+)%% to all elemental resistances$",
        "a986a73b26a7cbdf",
        &Mods([stat("TotemElementalResist").base(num())]),
    ),
    Binding::special(
        "^totems gain %+(%d+)%% to all maximum elemental resistances$",
        "f29d6f6d019a6767",
        &Mods([stat("TotemElementalResistMax").base(num())]),
    ),
    Binding::special(
        "^minions revive (%d+)%% faster$",
        "cedc7110cc570c32",
        &Mods([stat("MinionRevivalSpeed").inc(num())]),
    ),
];
