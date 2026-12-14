//! The "Buffs/debuffs" section of `specialModList`
//! (design note 0007 §7.4, M2-20).

// Behaviour reference: Modules/ModParser.lua specialModList (lines 4355, 4503, 4680) @ 868135ae

use super::Binding;
use super::combinators::{Mods, num, stat};

pub(super) const BINDINGS: &[Binding] = &[
    Binding::special(
        "^break (%d+)%% increased armour$",
        "bfd2e045dd66cf5d",
        &Mods([stat("ArmourBreakPerHit").inc(num())]),
    ),
    Binding::special(
        "^(%d+)%% increased life regeneration rate$",
        "4d5fef4d8f9f8889",
        &Mods([stat("LifeRegen").inc(num())]),
    ),
    Binding::special(
        "^debuffs on you expire (%d+)%% faster$",
        "ac7163d85087774e",
        &Mods([stat("SelfDebuffExpirationRate").base(num())]),
    ),
];
