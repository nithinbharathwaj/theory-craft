//! The "Traps, Mines" to "Minions" sections of `specialModList`
//! (design note 0007 §7.4, M2-21).

// Behaviour reference: Modules/ModParser.lua specialModList (lines 4744, 4761, 4762, 4768, 4785,
// 4928, 4929, 4931) @ 868135ae

use super::Binding;
use super::combinators::Field::{Arg, Bool, Str};
use super::combinators::Source::First;
use super::combinators::{Mods, lit, num, skill_type, stat, table};

pub(super) const BINDINGS: &[Binding] = &[
    Binding::special(
        "^totems gain %+(%d+)%% to all elemental resistances$",
        "a986a73b26a7cbdf",
        &Mods([stat("TotemElementalResist").base(num())]),
    ),
    Binding::special(
        "^totems gain %+(%d+)%% to all maximum elemental resistances$",
        "f29d6f6d019a6767",
        &Mods([stat("TotemElementalResistMax").base(num())]),
    ),
    Binding::special(
        "^minions revive (%d+)%% faster$",
        "cedc7110cc570c32",
        &Mods([stat("MinionRevivalSpeed").inc(num())]),
    ),
    Binding::special(
        "^minions gain (%d+)%% of their maximum life as extra maximum energy shield$",
        "76d5c1ea99e8d19a",
        &Mods([stat("EnergyShield")
            .base(lit(1.0))
            .tag(table(&[
                ("type", Str("PercentStat")),
                ("stat", Str("Life")),
                ("percent", Arg(First)),
            ]))
            .inside("MinionModifier")]),
    ),
    Binding::special(
        "^minions recoup (%d+)%% of damage taken as life$",
        "bd7403be7047ae89",
        &Mods([stat("LifeRecoup").base(num()).inside("MinionModifier")]),
    ),
    Binding::special(
        "^temporary minion skills have %+(%d+) to limit of minions summoned$",
        "b2119e431906785d",
        &Mods([stat("ActiveMinionLimit").base(num()).tag(table(&[
            ("type", Str("BaseFlag")),
            ("baseFlag", Str("duration")),
            ("neg", Bool(true)),
        ]))]),
    ),
    Binding::special(
        "^every rage also grants you (%d+)%% increased minion damage$",
        "b3c39814b649fa16",
        &Mods([stat("Damage")
            .inc(num())
            .tag(table(&[
                ("type", Str("Multiplier")),
                ("var", Str("RageEffect")),
                ("actor", Str("player")),
            ]))
            .inside("MinionModifier")]),
    ),
    Binding::special(
        "^hazards have (%d+)%% chance to rearm after they are triggered$",
        "26568617b417df94",
        &Mods([stat("HazardRearmChance")
            .base(num())
            .tag(skill_type("Hazard"))]),
    ),
];
