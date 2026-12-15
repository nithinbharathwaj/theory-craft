//! The "Generic Ailments" to "Elemental Ailments" sections of `specialModList`
//! (design note 0007 §7.4, M2-18).

// Behaviour reference: Modules/ModParser.lua specialModList (lines 3992, 4002) @ 868135ae

use super::Binding;
use super::combinators::{Mods, num, stat};

pub(super) const BINDINGS: &[Binding] = &[
    Binding::special(
        "^damaging ailments deal damage (%d+)%% faster$",
        "f4cbb66fe071981a",
        &Mods([
            stat("IgniteFaster").inc(num()),
            stat("BleedFaster").inc(num()),
            stat("PoisonFaster").inc(num()),
        ]),
    ),
    Binding::special(
        "^ignites you inflict deal damage (%d+)%% faster$",
        "a7db361a3483c1f9",
        &Mods([stat("IgniteFaster").inc(num())]),
    ),
];
