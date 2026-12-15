//! The "Generic Ailments" to "Elemental Ailments" sections of `specialModList`
//! (design note 0007 §7.4, M2-18).

// Behaviour reference: Modules/ModParser.lua specialModList (lines 3990, 3992, 4002) @ 868135ae

use super::Binding;
use super::combinators::{Mods, flag, num, stat};

pub(super) const BINDINGS: &[Binding] = &[
    Binding::special(
        "^damaging ailments deal damage (%d+)%% faster$",
        "f1ba5e06dce82dff",
        &Mods([
            stat("IgniteFaster").inc(num()),
            stat("BleedFaster").inc(num()),
            stat("PoisonFaster").inc(num()),
        ]),
    ),
    Binding::special(
        "^ignites you inflict deal damage (%d+)%% faster$",
        "b2909df0d77449d9",
        &Mods([stat("IgniteFaster").inc(num())]),
    ),
    Binding::special(
        "^targets can be affected by %+(%d+) of your poisons at the same time$",
        "cc9afbf218834f2a",
        &Mods([flag("PoisonCanStack"), stat("PoisonStacks").base(num())]),
    ),
];
