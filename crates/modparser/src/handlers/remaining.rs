//! The "Knockback" to "handled in item parsing" sections of `specialModList`, and the functions
//! defined after the table (design note 0007 §7.4, M2-23).

// Behaviour reference: Modules/ModParser.lua specialModList (lines 5613, 5616, 5619, 5622, 5627,
// 5653, 5663, 5727, 5770, 5777, 5782, 5786, 5819, 5947, 5948, 5970, 5974, 5978, 6234, 6235, 6236, 6237,
// 6238, 6239) @ 868135ae

use super::Binding;
use super::combinators::Field::{Div, SkillTypeUpper, Str};
use super::combinators::Source::{Cap, First};
use super::combinators::{Mods, cap, field, lit, num, skill_type, stat, table, while_};

pub(super) const BINDINGS: &[Binding] = &[
    Binding::special(
        "^life flasks gain (%d*%.?%d+) charges? per second$",
        "9019d61040634cbf",
        &Mods([stat("LifeFlaskChargesGenerated").base(num())]),
    ),
    Binding::special(
        "^mana flasks gain (%d*%.?%d+) charges? per second$",
        "598db9dd3d8dcca4",
        &Mods([stat("ManaFlaskChargesGenerated").base(num())]),
    ),
    Binding::special(
        "^charms gain (%d*%.?%d+) charges? per second$",
        "341f027f11cfc754",
        &Mods([stat("CharmChargesGenerated").base(num())]),
    ),
    Binding::special(
        "^h?a?s? ?+?(%d+) charm slots?$",
        "3d878c932ea8802c",
        &Mods([stat("CharmLimit").base(num())]),
    ),
    Binding::special(
        "^non%-unique time%-lost jewels have (%d+)%% increased radius$",
        "58567993a54fa5a7",
        &Mods([stat("NonUniqueTimeLostJewelRadius").inc(num())]),
    ),
    Binding::special(
        "^remnants you create have (%d+)%% increased effect$",
        "d9c0ee7a483420a3",
        &Mods([stat("RemnantEffect").inc(num())]),
    ),
    Binding::special(
        "^reserves (%d+)%% of life$",
        "53909db116ea1f4b",
        &Mods([stat("ExtraLifeReserved").base(num())]),
    ),
    Binding::special(
        "^(%d+)%% of physical damage from hits taken as damage of a random element$",
        "787d488e92f1d1b2",
        &Mods([
            stat("PhysicalDamageFromHitsTakenAsFire").base(field(Div(First, 3.0))),
            stat("PhysicalDamageFromHitsTakenAsCold").base(field(Div(First, 3.0))),
            stat("PhysicalDamageFromHitsTakenAsLightning").base(field(Div(First, 3.0))),
        ]),
    ),
    Binding::special(
        "^equipment and skill gems have (%d+)%% reduced attribute requirements$",
        "693f66c7a70c5eb1",
        &Mods([stat("GlobalAttributeRequirements").inc(num().neg())]),
    ),
    Binding::special(
        "^(%d+)%% increased total power counted by warcries$",
        "63b420646720663d",
        &Mods([stat("WarcryPower").inc(num())]),
    ),
    Binding::special(
        "^warcries have a minimum of (%d+) power$",
        "41d05432c75adf2f",
        &Mods([stat("MinimumWarcryPower").base(num())]),
    ),
    Binding::special(
        "^inherent loss of rage is (%d+)%% slower$",
        "a7d7731c860755c7",
        &Mods([stat("InherentRageLoss").inc(num().neg())]),
    ),
    Binding::special(
        "^inherent rage loss starts (%d+) seconds? later$",
        "4fa0afa842cb045e",
        &Mods([stat("InherentRageLossDelay").base(num())]),
    ),
    Binding::special(
        "^(%d+)%% reduced movement speed penalty from using skills while moving$",
        "ca4ad0a9be7b4acb",
        &Mods([stat("MovementSpeedPenalty").inc(num().neg())]),
    ),
    Binding::special(
        "^(%d+)%% reduced movement speed penalty while readied$",
        "22ecfd52d99b6a0f",
        &Mods([stat("MovementSpeedPenalty")
            .inc(num().neg())
            .tag(while_("Readied"))]),
    ),
    Binding::special(
        "^(%d+)%% less movement speed penalty from using skills while moving$",
        "57068648197b90c5",
        &Mods([stat("MovementSpeedPenalty").more(num().neg())]),
    ),
    Binding::special(
        "^charms applied to you have (%d+)%% increased effect$",
        "667ecbded974ef78",
        &Mods([stat("CharmEffect").inc(num()).tag(table(&[
            ("type", Str("ActorCondition")),
            ("actor", Str("player")),
        ]))]),
    ),
    Binding::special(
        "^warcries empower an additional attack$",
        "0677475e87a4c372",
        &Mods([stat("ExtraEmpoweredAttacks").base(lit(1.0))]),
    ),
    Binding::special(
        "^triple attribute requirements of martial weapons$",
        "804d0dd0972a95d5",
        &Mods([stat("GlobalWeaponAttributeRequirements").more(lit(200.0))]),
    ),
    Binding::special(
        "^(%d+)%% increased reservation efficiency of skills which create undead minions$",
        "a856ef321c542f3b",
        &Mods([stat("ReservationEfficiency")
            .inc(num())
            .tag(skill_type("CreatesUndeadMinion"))]),
    ),
    Binding::special(
        "^base critical hit chance for spells is (%d+)%%$",
        "fda06f3abc1c2551",
        &Mods([stat("CritChanceBase")
            .override_(num())
            .tag(skill_type("Spell"))]),
    ),
    Binding::special(
        "^(%d+)%% reduced movement speed penalty from using (%D+) skills while moving$",
        "305bf3a7239fb24f",
        &Mods([stat("MovementSpeedPenalty").inc(cap(1).neg()).tag(table(&[
            ("type", Str("SkillType")),
            ("skillType", SkillTypeUpper(Cap(2))),
        ]))]),
    ),
    Binding::special(
        "^(%d+)%% reduced movement speed penalty while actively blocking$",
        "227f9894312acecd",
        &Mods([stat("MovementSpeedPenalty")
            .inc(num().neg())
            .tag(skill_type("ActiveBlock"))]),
    ),
    Binding::special(
        "^(%d+)%% reduced movement speed penalty while blocking$",
        "80176bfe894c4847",
        &Mods([stat("MovementSpeedPenalty")
            .inc(num().neg())
            .tag(skill_type("ActiveBlock"))]),
    ),
];
