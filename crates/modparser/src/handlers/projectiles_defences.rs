//! The "Projectiles" to "Defences" sections of `specialModList`
//! (design note 0007 §7.4, M2-22).

// Behaviour reference: Modules/ModParser.lua specialModList (lines 4950, 5021, 5023, 5024, 5098, 5163, 5372, 5473, 5474) @ 868135ae

use tc_core::model::ModFlags;

use super::Binding;
use super::combinators::{Mods, num, stat, while_};

pub(super) const BINDINGS: &[Binding] = &[
    Binding::special(
        "^%+(%d+)%% surpassing chance to fire an additional projectile$",
        "fff38b6e1213bb98",
        &Mods([stat("SurpassingProjectileChance").base(num())]),
    ),
    Binding::special(
        "^(%d+)%% increased bonuses gained from equipped quiver$",
        "70b6d531c9b51855",
        &Mods([stat("EffectOfBonusesFromQuiver").inc(num())]),
    ),
    Binding::special(
        "^(%d+)%% less bonuses gained from equipped wand$",
        "8bc05c98b004153f",
        &Mods([stat("EffectOfBonusesFromWand").more(num().neg())]),
    ),
    Binding::special(
        "^(%d+)%% reduced bonuses gained from equipped focus$",
        "888df0a830b595f5",
        &Mods([stat("EffectOfBonusesFromFocus").inc(num().neg())]),
    ),
    Binding::special(
        "^gain (%d+) life on dealing an opening blow$",
        "a51f8610b070128f",
        &Mods([stat("LifeOnHit")
            .base(num())
            .flags(ModFlags::HIT)
            .tag(while_("OpeningBlow"))]),
    ),
    Binding::special(
        "^recover (%d+) life when you block$",
        "511e264a7faddf46",
        &Mods([stat("LifeOnBlock").base(num())]),
    ),
    Binding::special(
        "^(%d+)%% increased maximum life, mana and energy shield$",
        "e111464569e02552",
        &Mods([
            stat("Life").inc(num()),
            stat("Mana").inc(num()),
            stat("EnergyShield").inc(num()),
        ]),
    ),
    Binding::special(
        "^(%d+)%% of damage from hits is taken from your nearest totem's life before you$",
        "2bb97b368110d3bf",
        &Mods([stat("TakenFromTotemsBeforeYou")
            .base(num())
            .tag(while_("HaveTotem"))]),
    ),
    Binding::special(
        "^(%d+)%% of damage from hits is taken from your damageable companion's life before you$",
        "3fe5e50fa694566e",
        &Mods([stat("TakenFromCompanionBeforeYou").base(num())]),
    ),
];
