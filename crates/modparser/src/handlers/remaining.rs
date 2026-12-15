//! The "Knockback" to "handled in item parsing" sections of `specialModList`, and the functions
//! defined after the table (design note 0007 §7.4, M2-23).

// Behaviour reference: Modules/ModParser.lua specialModList (lines 5613, 5616, 5619, 5622, 5653, 5663, 5770, 5782, 5947, 5948, 5970, 5974, 6234, 6238, 6239) @ 868135ae

use super::Binding;
use super::combinators::{Mods, num, stat, while_};

pub(super) const BINDINGS: &[Binding] = &[
    Binding::special(
        "^life flasks gain (%d*%.?%d+) charges? per second$",
        "9e361fbe1a55a149",
        &Mods([stat("LifeFlaskChargesGenerated").base(num())]),
    ),
    Binding::special(
        "^mana flasks gain (%d*%.?%d+) charges? per second$",
        "5746f6d34fab53bc",
        &Mods([stat("ManaFlaskChargesGenerated").base(num())]),
    ),
    Binding::special(
        "^charms gain (%d*%.?%d+) charges? per second$",
        "8dbdc31bc7d5173e",
        &Mods([stat("CharmChargesGenerated").base(num())]),
    ),
    Binding::special(
        "^h?a?s? ?+?(%d+) charm slots?$",
        "fa6deefa00241568",
        &Mods([stat("CharmLimit").base(num())]),
    ),
    Binding::special(
        "^non%-unique time%-lost jewels have (%d+)%% increased radius$",
        "6ce79c5302631bff",
        &Mods([stat("NonUniqueTimeLostJewelRadius").inc(num())]),
    ),
    Binding::special(
        "^remnants you create have (%d+)%% increased effect$",
        "70e911c29b5561ce",
        &Mods([stat("RemnantEffect").inc(num())]),
    ),
    Binding::special(
        "^reserves (%d+)%% of life$",
        "521cb43e3f853ad5",
        &Mods([stat("ExtraLifeReserved").base(num())]),
    ),
    Binding::special(
        "^equipment and skill gems have (%d+)%% reduced attribute requirements$",
        "8c09f87d64b5278e",
        &Mods([stat("GlobalAttributeRequirements").inc(num().neg())]),
    ),
    Binding::special(
        "^(%d+)%% increased total power counted by warcries$",
        "68ec3672cff006b0",
        &Mods([stat("WarcryPower").inc(num())]),
    ),
    Binding::special(
        "^warcries have a minimum of (%d+) power$",
        "6482b4861135040e",
        &Mods([stat("MinimumWarcryPower").base(num())]),
    ),
    Binding::special(
        "^inherent loss of rage is (%d+)%% slower$",
        "7ee8bf2bf9698e98",
        &Mods([stat("InherentRageLoss").inc(num().neg())]),
    ),
    Binding::special(
        "^inherent rage loss starts (%d+) seconds? later$",
        "9c5bf0f60c4cb1c9",
        &Mods([stat("InherentRageLossDelay").base(num())]),
    ),
    Binding::special(
        "^(%d+)%% reduced movement speed penalty from using skills while moving$",
        "078a6810603d3134",
        &Mods([stat("MovementSpeedPenalty").inc(num().neg())]),
    ),
    Binding::special(
        "^(%d+)%% reduced movement speed penalty while readied$",
        "eaf620b816b388b7",
        &Mods([stat("MovementSpeedPenalty")
            .inc(num().neg())
            .tag(while_("Readied"))]),
    ),
    Binding::special(
        "^(%d+)%% less movement speed penalty from using skills while moving$",
        "1e438d885b963a8d",
        &Mods([stat("MovementSpeedPenalty").more(num().neg())]),
    ),
];
