//! The "Masteries" to "Leech Related" sections of `specialModList`
//! (design note 0007 §7.4, M2-12).

// Behaviour reference: Modules/ModParser.lua specialModList (lines 2755, 2757, 2758) @ 868135ae

use tc_core::model::ModFlags;

use super::Binding;
use super::combinators::{Mods, num, stat, while_};

pub(super) const BINDINGS: &[Binding] = &[
    Binding::special(
        "^ancestrally boosted attacks deal (%d+)%% increased damage$",
        "efdff64c6c2620a3",
        &Mods([stat("AncestralBoostDamage")
            .inc(num())
            .flags(ModFlags::ATTACK)]),
    ),
    Binding::special(
        "^(%d+)%% increased area of effect of ancestrally boosted attacks$",
        "5f60cf4c19bc628a",
        &Mods([stat("AncestralBoostAreaOfEffect")
            .inc(num())
            .flags(ModFlags::ATTACK)]),
    ),
    Binding::special(
        "^empowered attacks deal (%d+)%% increased damage$",
        "a86ca630b1d0e174",
        &Mods([stat("EmpoweredIncrease")
            .inc(num())
            .flags(ModFlags::ATTACK)
            .tag(while_("Empowered"))]),
    ),
];
