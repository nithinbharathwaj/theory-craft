//! The "Traps, Mines" to "Minions" sections of `specialModList`
//! (design note 0007 §7.4, M2-21).

// Behaviour reference: Modules/ModParser.lua specialModList (lines 4744, 4749, 4754, 4761, 4762,
// 4763, 4768, 4780, 4785, 4786, 4787, 4788, 4789, 4796, 4819, 4928, 4929, 4931) @ 868135ae

use tc_core::model::{KeywordFlags, ModFlags};

use super::Binding;
use super::combinators::Field::{Arg, Bool, Str, ToNumber};
use super::combinators::Source::{Cap, First};
use super::combinators::{Mods, TagLit, flag, lit, num, skill_type, stat, table};

/// `{ type = "PerStat", stat = "Dex", div = tonumber(div) }`, `div` the second capture.
const PER_DEXTERITY: &[TagLit] = &[table(&[
    ("type", Str("PerStat")),
    ("stat", Str("Dex")),
    ("div", ToNumber(Cap(2))),
])];

/// `{ type = "PercentStat", stat = "LifeFlaskRecovery", percent = percent }`, `percent` the
/// second capture.
const FLASK_RECOVERY: TagLit = table(&[
    ("type", Str("PercentStat")),
    ("stat", Str("LifeFlaskRecovery")),
    ("percent", Arg(Cap(2))),
]);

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
    Binding::special(
        "^totems fire (%d+) additional projectiles$",
        "d90bb6e03f6e4b9e",
        &Mods([stat("ProjectileCount")
            .base(num())
            .keyword(KeywordFlags::TOTEM)]),
    ),
    Binding::special(
        "^bow attacks consume (%d+)%% of your maximum life flask charges if possible to deal added physical damage equal to (%d+)%% of flask's life recovery amount$",
        "28f344afeb600948",
        &Mods([
            stat("PhysicalMin")
                .base(lit(1.0))
                .flags(ModFlags::ATTACK.union(ModFlags::BOW))
                .tag(FLASK_RECOVERY),
            stat("PhysicalMax")
                .base(lit(1.0))
                .flags(ModFlags::ATTACK.union(ModFlags::BOW))
                .tag(FLASK_RECOVERY),
        ]),
    ),
    Binding::special(
        "^totems reserve (%d+) spirit each$",
        "567a4de3a3aea79a",
        &Mods([
            flag("AncestralBond"),
            stat("ExtraSpirit")
                .base(num())
                .tag(skill_type("SummonsTotem")),
        ]),
    ),
    Binding::special(
        "^minions have (%d+)%% chance to poison enemies on hit$",
        "de809bd47aaa01de",
        &Mods([stat("PoisonChance").base(num()).inside("MinionModifier")]),
    ),
    Binding::special(
        "^(%d+)%% increased minion attack speed per (%d+) dexterity$",
        "905284ab06ec4b46",
        &Mods([stat("Speed")
            .inc(num())
            .flags(ModFlags::ATTACK)
            .inside_with("MinionModifier", PER_DEXTERITY)]),
    ),
    Binding::special(
        "^(%d+)%% increased minion movement speed per (%d+) dexterity$",
        "f7cb53b3cd971d7a",
        &Mods([stat("MovementSpeed")
            .inc(num())
            .inside_with("MinionModifier", PER_DEXTERITY)]),
    ),
    Binding::special(
        "^minions deal (%d+)%% increased damage per (%d+) dexterity$",
        "cf62ff12845afe3d",
        &Mods([stat("Damage")
            .inc(num())
            .inside_with("MinionModifier", PER_DEXTERITY)]),
    ),
    Binding::special(
        "^minions' resistances are equal to yours$",
        "7acaaeaa174ff68c",
        &Mods([
            stat("FireResist")
                .override_(lit(1.0))
                .tag(table(&[
                    ("type", Str("PerStat")),
                    ("stat", Str("FireResist")),
                    ("actor", Str("parent")),
                ]))
                .inside("MinionModifier"),
            stat("ColdResist")
                .override_(lit(1.0))
                .tag(table(&[
                    ("type", Str("PerStat")),
                    ("stat", Str("ColdResist")),
                    ("actor", Str("parent")),
                ]))
                .inside("MinionModifier"),
            stat("LightningResist")
                .override_(lit(1.0))
                .tag(table(&[
                    ("type", Str("PerStat")),
                    ("stat", Str("LightningResist")),
                    ("actor", Str("parent")),
                ]))
                .inside("MinionModifier"),
            stat("ChaosResist")
                .override_(lit(1.0))
                .tag(table(&[
                    ("type", Str("PerStat")),
                    ("stat", Str("ChaosResist")),
                    ("actor", Str("parent")),
                ]))
                .inside("MinionModifier"),
        ]),
    ),
    Binding::special(
        "^(%d+)%% increased golem damage for each type of golem you have summoned$",
        "7a1ab1a50e2393e4",
        &Mods([
            stat("Damage")
                .inc(num())
                .tag(table(&[
                    ("type", Str("ActorCondition")),
                    ("actor", Str("parent")),
                    ("var", Str("HavePhysicalGolem")),
                ]))
                .inside_with("MinionModifier", &[skill_type("Golem")]),
            stat("Damage")
                .inc(num())
                .tag(table(&[
                    ("type", Str("ActorCondition")),
                    ("actor", Str("parent")),
                    ("var", Str("HaveLightningGolem")),
                ]))
                .inside_with("MinionModifier", &[skill_type("Golem")]),
            stat("Damage")
                .inc(num())
                .tag(table(&[
                    ("type", Str("ActorCondition")),
                    ("actor", Str("parent")),
                    ("var", Str("HaveColdGolem")),
                ]))
                .inside_with("MinionModifier", &[skill_type("Golem")]),
            stat("Damage")
                .inc(num())
                .tag(table(&[
                    ("type", Str("ActorCondition")),
                    ("actor", Str("parent")),
                    ("var", Str("HaveFireGolem")),
                ]))
                .inside_with("MinionModifier", &[skill_type("Golem")]),
            stat("Damage")
                .inc(num())
                .tag(table(&[
                    ("type", Str("ActorCondition")),
                    ("actor", Str("parent")),
                    ("var", Str("HaveChaosGolem")),
                ]))
                .inside_with("MinionModifier", &[skill_type("Golem")]),
            stat("Damage")
                .inc(num())
                .tag(table(&[
                    ("type", Str("ActorCondition")),
                    ("actor", Str("parent")),
                    ("var", Str("HaveCarrionGolem")),
                ]))
                .inside_with("MinionModifier", &[skill_type("Golem")]),
        ]),
    ),
    Binding::special(
        "^golems summoned in the past 8 seconds deal (%d+)%% increased damage$",
        "bf41f0305c359b91",
        &Mods([stat("Damage")
            .inc(num())
            .tag(table(&[
                ("type", Str("ActorCondition")),
                ("actor", Str("parent")),
                ("var", Str("SummonedGolemInPast8Sec")),
            ]))
            .inside_with("MinionModifier", &[skill_type("Golem")])]),
    ),
];
