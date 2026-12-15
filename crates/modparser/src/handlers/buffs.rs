//! The "Buffs/debuffs" section of `specialModList`
//! (design note 0007 §7.4, M2-20).

// Behaviour reference: Modules/ModParser.lua specialModList (lines 4352, 4355, 4388, 4503, 4680,
// 4681) @ 868135ae

use super::Binding;
use super::combinators::Source::Cap;
use super::combinators::{Mods, num, skill_type, stat, stat_upper, while_};

pub(super) const BINDINGS: &[Binding] = &[
    Binding::special(
        "^break (%d+)%% increased armour$",
        "3833f46e6d794655",
        &Mods([stat("ArmourBreakPerHit").inc(num())]),
    ),
    Binding::special(
        "^(%d+)%% increased life regeneration rate$",
        "ad6bd290a3a6587b",
        &Mods([stat("LifeRegen").inc(num())]),
    ),
    Binding::special(
        "^debuffs on you expire (%d+)%% faster$",
        "7a33bc29fac1b12c",
        &Mods([stat("SelfDebuffExpirationRate").base(num())]),
    ),
    Binding::special(
        "^(%d+)%% chance for (%w*) ?damage with hits to be lucky$",
        "93b7b14a42eeee8a",
        &Mods([stat_upper("", Cap(2), "LuckyHitsChance").base(num())]),
    ),
    Binding::special(
        "^targets cursed by you have at least (%d+)%% of life reserved$",
        "2d9a5dc40912e309",
        &Mods([stat("LifeReservationPercent")
            .base(num())
            .tag(while_("Cursed"))
            .inside("EnemyModifier")]),
    ),
    Binding::special(
        "^buffs on you expire (%d+)%% slower$",
        "cff34cf1c6766e8e",
        &Mods([stat("Duration").inc(num()).tag(skill_type("Buff"))]),
    ),
];
