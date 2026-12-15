//! The "Silks of Veneration" to "Druid -- Oracle" sections of `specialModList`
//! (design note 0007 §7.4, M2-15).

// Behaviour reference: Modules/ModParser.lua specialModList (lines 3403, 3463, 3466, 3472, 3477) @
// 868135ae

use super::Binding;
use super::combinators::{Mods, flag, num, stat, while_};

pub(super) const BINDINGS: &[Binding] = &[
    Binding::special(
        "^(%d+)%% increased effect of small passive skills$",
        "7a4933b296395a28",
        &Mods([stat("SmallPassiveSkillEffect").inc(num())]),
    ),
    Binding::special(
        "^green: (%d+)%% less movement speed penalty from using skills while moving$",
        "198372f03f193a5f",
        &Mods([stat("MovementSpeedPenalty")
            .more(num().neg())
            .tag(while_("MostNumerousGreenSocketedSupports"))]),
    ),
    Binding::special(
        "^your chills can slow targets by up to a maximum of (%d+)%%$",
        "7f9658e8cb57f72c",
        &Mods([stat("ChillMax").override_(num())]),
    ),
    Binding::special(
        "^blue: skills have (%d+)%% less cost$",
        "d34eaf497976e349",
        &Mods([stat("Cost")
            .more(num().neg())
            .tag(while_("MostNumerousBlueSocketedSupports"))]),
    ),
    Binding::special(
        "^base maximum nightguard is (%d+)$",
        "79b8944b4827e062",
        &Mods([flag("PlayerHasNightguard"), stat("Nightguard").base(num())]),
    ),
];
