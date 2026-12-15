//! The "Three Dragons" to "Warrior - Smith of Kitava" sections of `specialModList`
//! (design note 0007 §7.4, M2-14).

// Behaviour reference: Modules/ModParser.lua specialModList (lines 3163, 3250, 3268, 3318, 3320,
// 3380, 3383) @ 868135ae

use tc_core::model::ModFlags;

use super::Binding;
use super::combinators::Field::Str;
use super::combinators::Source::Cap;
use super::combinators::{Mods, flag, lit, num, stat, stat_upper, table, while_};

pub(super) const BINDINGS: &[Binding] = &[
    Binding::special(
        "^(%d+) passive skill points become weapon set skill points$",
        "c27b5d63cbf08bde",
        &Mods([stat("PassivePointsToWeaponSetPoints").base(num())]),
    ),
    Binding::special(
        "^(%d+)%% of evasion rating also grants elemental damage reduction$",
        "27fe99bba47f6de1",
        &Mods([
            stat("EvasionAppliesToFireDamageTaken").base(num()),
            stat("EvasionAppliesToColdDamageTaken").base(num()),
            stat("EvasionAppliesToLightningDamageTaken").base(num()),
        ]),
    ),
    Binding::special(
        "^gain (%d+)%% base chance to block from equipped shield instead of the shield's value$",
        "b5d3623d88affd41",
        &Mods([stat("ReplaceShieldBlock")
            .override_(num())
            .tag(while_("UsingShield"))]),
    ),
    Binding::special(
        "^spells for which this sacrifice was fully made deal (%d+)%% more damage$",
        "8e0550e36cfd5c3a",
        &Mods([
            flag("EldritchEmpowerment"),
            stat("Damage")
                .more(num())
                .flags(ModFlags::SPELL)
                .tag(while_("EldritchEmpowermentSacrifice")),
        ]),
    ),
    Binding::special(
        "^double the number of your poisons that targets can be affected by at the same time$",
        "79f91bdef3a66002",
        &Mods([
            flag("PoisonCanStack"),
            stat("PoisonStacks").more(lit(100.0)),
        ]),
    ),
    Binding::special(
        "^body armour grants %+(%d+)%% of armour also applies to (%a+) damage$",
        "533c69341009158b",
        &Mods([stat_upper("ArmourAppliesTo", Cap(2), "DamageTaken")
            .base(num())
            .tag(table(&[
                ("type", Str("ItemCondition")),
                ("itemSlot", Str("Body Armour")),
                ("rarityCond", Str("NORMAL")),
            ]))]),
    ),
    Binding::special(
        "^body armour grants hits against you have (%d+)%% reduced critical damage bonus$",
        "76382583f785b51b",
        &Mods([stat("ReduceCritExtraDamage").base(num()).tag(table(&[
            ("type", Str("ItemCondition")),
            ("itemSlot", Str("Body Armour")),
            ("rarityCond", Str("NORMAL")),
        ]))]),
    ),
];
