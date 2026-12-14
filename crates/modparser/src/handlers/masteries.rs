//! The "Masteries" to "Leech Related" sections of `specialModList`
//! (design note 0007 §7.4, M2-12).

// Behaviour reference: Modules/ModParser.lua specialModList (lines 2757, 2758) @ 868135ae

use tc_core::model::ModFlags;

use super::Binding;
use super::combinators::{Mods, num, stat};

pub(super) const BINDINGS: &[Binding] = &[
    Binding::special(
        "^ancestrally boosted attacks deal (%d+)%% increased damage$",
        "099f0e5d8ce40501",
        &Mods([stat("AncestralBoostDamage")
            .inc(num())
            .flags(ModFlags::ATTACK)]),
    ),
    Binding::special(
        "^(%d+)%% increased area of effect of ancestrally boosted attacks$",
        "e920ec8def824cfa",
        &Mods([stat("AncestralBoostAreaOfEffect")
            .inc(num())
            .flags(ModFlags::ATTACK)]),
    ),
];
