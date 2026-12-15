//! The "Amazon" to "Elementalist" sections of `specialModList`
//! (design note 0007 §7.4, M2-13).

// Behaviour reference: Modules/ModParser.lua specialModList (lines 2844, 2929, 2934, 3013, 3035) @
// 868135ae

use super::Binding;
use super::combinators::Field::{Arg, Str};
use super::combinators::Source::First;
use super::combinators::{Mods, lit, num, stat, table};

pub(super) const BINDINGS: &[Binding] = &[
    Binding::special(
        "^grants (%d+) passive skill points?$",
        "dd1fe2e9613c6179",
        &Mods([stat("ExtraPoints").base(num())]),
    ),
    Binding::special(
        "^(%d+)%% of life loss from hits is prevented, then that much life is lost over 4 seconds instead$",
        "83784a7e823b3cae",
        &Mods([stat("LifeLossPrevented").base(num())]),
    ),
    Binding::special(
        "^(%d+)%% of your current energy shield is added to your armour for determining your physical damage reduction from armour$",
        "908382637d7c8e6e",
        &Mods([stat("EnergyShieldAppliesToPhysicalDamageTaken").base(num())]),
    ),
    Binding::special(
        "^exposure you inflict lowers resistances by an additional (%-?%d+)%%$",
        "761989b83b4ffc44",
        &Mods([stat("ExtraExposure").base(num())]),
    ),
    Binding::special(
        "^gain additional maximum life equal to (%d+)%% of the (i?t?e?m? ?)energy shield on equipped body armour$",
        "b1ab3572ded3f7c9",
        &Mods([stat("Life").base(lit(1.0)).tag(table(&[
            ("type", Str("PercentStat")),
            ("stat", Str("EnergyShieldOnBody Armour")),
            ("percent", Arg(First)),
        ]))]),
    ),
];
