//! The "Item local modifiers" to "Self hit dmg" sections of `specialModList`
//! (design note 0007 §7.4, M2-16).

// Behaviour reference: Modules/ModParser.lua specialModList (lines 3631, 3632, 3633, 3636, 3638,
// 3639) @ 868135ae

use super::Binding;
use super::combinators::{Mods, num, skill_type, stat};

pub(super) const BINDINGS: &[Binding] = &[
    Binding::special(
        "^meta skills gain (%d+)%% increased energy$",
        "8ca85f6f9229968a",
        &Mods([stat("EnergyGenerated").inc(num()).tag(skill_type("Meta"))]),
    ),
    Binding::special(
        "^meta skills gain (%d+)%% reduced energy$",
        "597b8bd82c7f78e7",
        &Mods([stat("EnergyGenerated")
            .inc(num().neg())
            .tag(skill_type("Meta"))]),
    ),
    Binding::special(
        "^meta skills gain (%d+)%% more energy$",
        "6c5da64f5fb01e66",
        &Mods([stat("EnergyGenerated").more(num()).tag(skill_type("Meta"))]),
    ),
    Binding::special(
        "^(%d+)%% chance for trigger skills to refund half of energy spent$",
        "b739bd18676d8b7c",
        &Mods([stat("EnergyRefundChance")
            .base(num())
            .tag(skill_type("Triggers"))]),
    ),
    Binding::special(
        "^invocated skills have (%d+)%% increased maximum energy$",
        "3d9a7b7787ca2909",
        &Mods([stat("MaximumEnergy")
            .inc(num())
            .tag(skill_type("Invocation"))]),
    ),
    Binding::special(
        "^invocated spells have (%d+)%% chance to consume half as much energy$",
        "548db6cf038994b9",
        &Mods([stat("EnergyConsumeHalfChance")
            .base(num())
            .tag(skill_type("Invocation"))]),
    ),
];
