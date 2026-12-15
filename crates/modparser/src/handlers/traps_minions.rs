//! The "Traps, Mines" to "Minions" sections of `specialModList`
//! (design note 0007 §7.4, M2-21).

// Behaviour reference: Modules/ModParser.lua specialModList (lines 4761, 4762, 4768) @ 868135ae

use super::Binding;
use super::combinators::{Mods, num, stat};

pub(super) const BINDINGS: &[Binding] = &[
    Binding::special(
        "^totems gain %+(%d+)%% to all elemental resistances$",
        "7584370f67e0b11b",
        &Mods([stat("TotemElementalResist").base(num())]),
    ),
    Binding::special(
        "^totems gain %+(%d+)%% to all maximum elemental resistances$",
        "b6c292fc440d66e3",
        &Mods([stat("TotemElementalResistMax").base(num())]),
    ),
    Binding::special(
        "^minions revive (%d+)%% faster$",
        "2ffb8ba0a1659287",
        &Mods([stat("MinionRevivalSpeed").inc(num())]),
    ),
];
