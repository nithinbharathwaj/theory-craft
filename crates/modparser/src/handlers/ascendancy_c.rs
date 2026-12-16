//! The "Silks of Veneration" to "Druid -- Oracle" sections of `specialModList`
//! (design note 0007 §7.4, M2-15).

// Behaviour reference: Modules/ModParser.lua specialModList (lines 3399, 3403, 3450, 3453, 3456,
// 3463, 3466, 3472, 3473, 3477) @ 868135ae

use super::Binding;
use super::combinators::Field::{Arg, List, Num, SkillType, Str};
use super::combinators::Source::Cap;
use super::combinators::{Mods, flag, num, stat, table, while_};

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
    Binding::special(
        "^defend against hits as though you had (%d+)%% more armour per (%d+)%% current energy shield$",
        "7b0df13e45d27944",
        &Mods([stat("ArmourDefense")
            .max(num())
            .tag(table(&[
                ("type", Str("Multiplier")),
                ("var", Str("CurrentEnergyShield")),
                ("div", Arg(Cap(2))),
                ("limit", Num(150.0)),
            ]))
            .tags(&[while_("UseCurrentEnergyShield")])]),
    ),
    Binding::special(
        "^skills have (%d+)%% increased critical hit chance per connected blue support gem$",
        "f99dc658c0c48ece",
        &Mods([stat("SkillCritChanceIncreasedPerBlueSupport").flag_value(num())]),
    ),
    Binding::special(
        "^skills deal (%d+)%% increased damage per connected red support gem$",
        "ed5e1841a706efa7",
        &Mods([stat("SkillDamageIncreasedPerRedSupport").flag_value(num())]),
    ),
    Binding::special(
        "^skills have (%d+)%% increased skill speed per connected green support gem$",
        "ec55441911de6b64",
        &Mods([stat("SkillSpeedIncreasedPerGreenSupport").flag_value(num())]),
    ),
    Binding::special(
        "^%+(%d+) to limit for elemental skills$",
        "570a7fcfa4ad636c",
        &Mods([stat("AdditionalCooldownUses").base(num()).tag(table(&[
            ("type", Str("SkillType")),
            (
                "skillTypeList",
                List(&[SkillType("Cold"), SkillType("Fire"), SkillType("Lightning")]),
            ),
        ]))]),
    ),
];
