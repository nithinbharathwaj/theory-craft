//! The "Amazon" to "Elementalist" sections of `specialModList`
//! (design note 0007 §7.4, M2-13).

// Behaviour reference: Modules/ModParser.lua specialModList (lines 2844, 2934, 3013, 3035) @ 868135ae

use super::Binding;
use super::combinators::{Mods, num, stat};

pub(super) const BINDINGS: &[Binding] = &[
    Binding::special(
        "^grants (%d+) passive skill points?$",
        "998df25d26f68178",
        &Mods([stat("ExtraPoints").base(num())]),
    ),
    Binding::special(
        "^(%d+)%% of life loss from hits is prevented, then that much life is lost over 4 seconds instead$",
        "9373f0bc67f26bb6",
        &Mods([stat("LifeLossPrevented").base(num())]),
    ),
    Binding::special(
        "^(%d+)%% of your current energy shield is added to your armour for determining your physical damage reduction from armour$",
        "7a4aef502626c408",
        &Mods([stat("EnergyShieldAppliesToPhysicalDamageTaken").base(num())]),
    ),
    Binding::special(
        "^exposure you inflict lowers resistances by an additional (%-?%d+)%%$",
        "000a8bc844773126",
        &Mods([stat("ExtraExposure").base(num())]),
    ),
];
