//! The "Silks of Veneration" to "Druid -- Oracle" sections of `specialModList`
//! (design note 0007 §7.4, M2-15).

// Behaviour reference: Modules/ModParser.lua specialModList (lines 3403, 3466, 3472) @ 868135ae

use super::Binding;
use super::combinators::{Mods, num, stat, while_};

pub(super) const BINDINGS: &[Binding] = &[
    Binding::special(
        "^(%d+)%% increased effect of small passive skills$",
        "a3bf04528db31002",
        &Mods([stat("SmallPassiveSkillEffect").inc(num())]),
    ),
    Binding::special(
        "^green: (%d+)%% less movement speed penalty from using skills while moving$",
        "9a1f2e7363a7311f",
        &Mods([stat("MovementSpeedPenalty")
            .more(num().neg())
            .tag(while_("MostNumerousGreenSocketedSupports"))]),
    ),
    Binding::special(
        "^your chills can slow targets by up to a maximum of (%d+)%%$",
        "b0346d3b02dd9048",
        &Mods([stat("ChillMax").override_(num())]),
    ),
];
