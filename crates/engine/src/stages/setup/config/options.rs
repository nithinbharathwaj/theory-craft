//! The modelled options' `apply` functions, as [`Rule`]s.

// Behaviour reference: src/Modules/ConfigOptions.lua configSettings § apply functions @ 868135ae

use tc_core::model::{ActorLink, ModKind, NameMatch};

use super::rules::{
    Always, Choice, DirectRead, Group, Reacts, Rule, Scale, Spec, Src, T, Val, Values, When,
};
use crate::ActorRef::{self, Enemy, Player};

/// The modelled options.
pub(super) static RULES: &[Rule] = &[
    always(
        "multiplierCurrentManaPercentage",
        &[player_base("Multiplier:CurrentManaPercentage").value(clamped(100.0, 0.0))],
    ),
    always(
        "multiplierCurrentEnergyShield",
        &[
            player_flag("Condition:UseCurrentEnergyShield"),
            player_base("Multiplier:CurrentEnergyShield"),
        ],
    ),
    choices(
        "resourceGainMode",
        &[
            is("AVERAGE", &[player_flag("Condition:AverageResourceGain")]),
            is("MAX", &[player_flag("Condition:MaxResourceGain")]),
        ],
    ),
    always(
        "targetBrandedEnemy",
        &[player_flag("Condition:TargetingBrandedEnemy")],
    ),
    always("ConcPathBypassCD", &[bypass_cooldown(&[CONSECRATED_PATH])]),
    always(
        "conditionCorruptingCryStages",
        &[player_base("Multiplier:CorruptingCryStageAfterFirst")
            .value(scaled(None, -1.0, 1.0))
            .tags(&[EFFECTIVE])],
    ),
    always(
        "inDemonForm",
        &[player_flag("Condition:DemonForm").tags(&[T::StatThreshold("Life", 2.0)])],
    ),
    always(
        "demonFormStacks",
        &[player_base("Multiplier:DemonFlameStacks").tags(&[T::Cond("DemonForm")])],
    ),
    always(
        "touchedDebuffsCount",
        &[
            touched("DamageTaken", 6.0, " Eroding Touch Stacks"),
            touched("ActionSpeed", -6.0, " Paralysing Touch Stacks"),
            touched("FlaskChargesGained", -9.0, " Diluting Touch Stacks"),
            touched("FlaskEffect", -9.0, " Diluting Touch Stacks"),
            touched("LifeRecoveryRate", -9.0, " Wasting Touch Stacks"),
            touched("EnergyShieldRecoveryRate", -9.0, " Wasting Touch Stacks"),
        ],
    ),
    always(
        "FlickerStrikeBypassCD",
        &[bypass_cooldown(&[FLICKER_STRIKE])],
    ),
    Rule {
        var: "elementalConfluxElement",
        values: Values::Only(&[
            Choice::Number(1.0),
            Choice::Number(2.0),
            Choice::Number(3.0),
            Choice::Number(4.0),
        ]),
        always: Always::Mods(&[]),
        groups: &[
            is_number(1.0, &conflux(3.0, 3.0, 3.0)),
            is_number(2.0, &conflux(1.0, 0.0, 0.0)),
            is_number(3.0, &conflux(0.0, 1.0, 0.0)),
            is_number(4.0, &conflux(0.0, 0.0, 1.0)),
        ],
    },
    Rule {
        var: "SecondsSinceInevitableCrit",
        values: Values::Any,
        always: Always::Mods(&[
            player_base("Multiplier:SecondsSinceInevitableCrit").tags(&[COMBAT])
        ]),
        groups: &[Group {
            when: When::Below(4.0),
            mods: &[
                player_flag("Condition:CritRecently").tags(&[COMBAT]),
                player_flag("Condition:SkillCritRecently").tags(&[COMBAT]),
            ],
        }],
    },
    always(
        "purpleFlameStacks",
        &[player_base("Multiplier:PurpleFlamesCount").value(scaled(Some(10.0), 0.0, 1.0))],
    ),
    always(
        "raiseSpectreEnableBuffs",
        &[enable_skill(&[T::SkillType("Buff"), SPECTRE])],
    ),
    always(
        "raiseSpectreEnableCurses",
        &[enable_skill(&[T::SkillType("AppliesCurse"), SPECTRE])],
    ),
    always(
        "sigilOfPowerStages",
        &[player_base("Multiplier:SigilOfPowerStage")],
    ),
    always(
        "summonCompanionEnableBuffs",
        &[enable_skill(&[T::SkillType("Buff"), COMPANION])],
    ),
    always(
        "summonCompanionEnableCurses",
        &[enable_skill(&[T::SkillType("AppliesCurse"), COMPANION])],
    ),
    always(
        "summonElementalRelicEnableAngerAura",
        &[enable_skill(&[T::SkillId("Anger"), RELIC])],
    ),
    always(
        "summonElementalRelicEnableHatredAura",
        &[enable_skill(&[T::SkillId("Hatred"), RELIC])],
    ),
    always(
        "summonElementalRelicEnableWrathAura",
        &[enable_skill(&[T::SkillId("Wrath"), RELIC])],
    ),
    always(
        "VigilantStrikeBypassCD",
        &[bypass_cooldown(&[VIGILANT_STRIKE])],
    ),
    always(
        "monsterPower",
        &[player_base("MonsterPower").kind(ModKind::Override)],
    ),
    choices(
        "enemySizePreset",
        &[
            is("Small", &[enemy_radius(2.0)]),
            is("Medium", &[enemy_radius(3.0)]),
            is("Large", &[enemy_radius(5.0)]),
            is("Huge", &[enemy_radius(11.0)]),
        ],
    ),
    choices(
        "repeatMode",
        &[
            is("AVERAGE", &repeat("Condition:averageRepeat")),
            is("FINAL", &repeat("Condition:alwaysFinalRepeat")),
            is("FINAL_DPS", &repeat("Condition:alwaysFinalRepeat")),
        ],
    ),
    always(
        "companionInPresence",
        &[player_flag("Condition:CompanionInPresence").tags(&[T::Cond("HaveCompanion")])],
    ),
    always(
        "multiplierWitheredStackCountSelf",
        &[player_base("Multiplier:WitheredStack")
            .value(clamped(10.0, 0.0))
            .tags(&[EFFECTIVE])],
    ),
    always(
        "multiplierStunnedRecently",
        &[player_base("Multiplier:StunnedRecently")
            .value(scaled(Some(100.0), 0.0, 1.0))
            .tags(&[COMBAT, T::Cond("StunnedRecently")])],
    ),
    always(
        "conditionChampionIntimidate",
        &[enemy_flag("Condition:ChampionIntimidate").tags(&[COMBAT])],
    ),
    always(
        "multiplierWarcryUsedRecently",
        &[player_base("Multiplier:WarcryUsedRecently")
            .value(scaled(Some(100.0), 0.0, 1.0))
            .tags(&[COMBAT, T::Cond("UsedWarcryRecently")])],
    ),
    always(
        "GamblesprintMovementSpeed",
        &[player_base("MovementSpeed")
            .kind(ModKind::Inc)
            .tags(&[COMBAT, T::Cond("HaveGamblesprint")])],
    ),
    always(
        "enemyDistance",
        &[player_base("Multiplier:enemyDistance").tags(&[EFFECTIVE])],
    ),
    always(
        "multiplierDifferentAmmoFired",
        &[player_base("Multiplier:DifferentAmmoFired").tags(&[EFFECTIVE])],
    ),
    always(
        "multiplierDifferentGrenadeFired",
        &[player_base("Multiplier:DifferentGrenadeFired").tags(&[EFFECTIVE])],
    ),
    always(
        "ScorchStacks",
        &[enemy_base("Multiplier:ScorchStacks").tags(&[EFFECTIVE])],
    ),
    always(
        "ChillStacks",
        &[enemy_base("Multiplier:ChillStacks").tags(&[EFFECTIVE])],
    ),
    always(
        "ShockStacks",
        &[enemy_base("Multiplier:ShockStacks").tags(&[EFFECTIVE])],
    ),
    always(
        "enemyCriticalWeaknessStacks",
        &[enemy_base("SelfCritChance")
            .value(clamped(10.0, 0.0))
            .source("Critical Weakness")
            .tags(&[T::Cond("ApplyCriticalWeakness")])],
    ),
    choices(
        "enemyIsBoss",
        &[
            Group {
                when: BOSSES,
                mods: &[
                    enemy_flag("Condition:Unique").tags(&[EFFECTIVE]),
                    enemy_flag("Condition:RareOrUnique").tags(&[EFFECTIVE]),
                ],
            },
            Group {
                when: PINNACLES,
                mods: &[enemy_flag("Condition:PinnacleBoss").tags(&[EFFECTIVE])],
            },
            Group {
                when: BOSSES,
                mods: &[
                    unique("CurseEffectOnSelf", ModKind::More, -50.0),
                    unique("ExposureEffectOnSelf", ModKind::More, -50.0),
                    unique("KnockbackDistanceOnSelf", ModKind::More, -75.0),
                    unique("SlowEffectOnSelf", ModKind::More, -50.0),
                    unique("MinimumMovementSpeed", ModKind::Base, 20.0),
                ],
            },
            is(
                "Uber",
                &[fixed(Enemy, "DamageTaken", ModKind::More, -70.0).source("Boss")],
            ),
            Group {
                when: BOSSES,
                mods: &[unique("PoiseThreshold", ModKind::More, 500.0)],
            },
            is(
                "Boss",
                &[unique("PoiseThreshold", ModKind::More, 213.0).source("Map Boss")],
            ),
            Group {
                when: PINNACLES,
                mods: &[unique("PoiseThreshold", ModKind::More, 838.0).source("Xesht")],
            },
            Group {
                when: BOSSES,
                mods: &[
                    fixed(Player, "WarcryPower", ModKind::Base, 20.0).source("Boss"),
                    fixed(Player, "Multiplier:EnemyPower", ModKind::Base, 20.0).source("Boss"),
                ],
            },
        ],
    ),
    always(
        "enemyLightningResist",
        &[enemy_base("LightningResist").source("EnemyConfig")],
    ),
    always(
        "enemyColdResist",
        &[enemy_base("ColdResist").source("EnemyConfig")],
    ),
    always(
        "enemyFireResist",
        &[enemy_base("FireResist").source("EnemyConfig")],
    ),
    always(
        "enemyChaosResist",
        &[enemy_base("ChaosResist").source("EnemyConfig")],
    ),
    always("enemyEvasion", &[enemy_base("Evasion")]),
    always("enemyArmour", &[enemy_base("Armour")]),
    Rule {
        var: "presetBossSkills",
        values: Values::Only(&[Choice::Text("None")]),
        always: Always::Mods(&[]),
        groups: &[],
    },
    always("conditionMoving", &[player_flag("Condition:Moving")]),
    always("conditionFullLife", &[player_flag("Condition:FullLife")]),
    always("conditionLowLife", &[player_flag("Condition:LowLife")]),
    always("conditionFullMana", &[player_flag("Condition:FullMana")]),
    always("conditionLowMana", &[player_flag("Condition:LowMana")]),
    always(
        "conditionFullEnergyShield",
        &[player_flag("Condition:FullEnergyShield")],
    ),
    always(
        "conditionLowEnergyShield",
        &[player_flag("Condition:LowEnergyShield")],
    ),
    always(
        "conditionHaveEnergyShield",
        &[player_flag("Condition:HaveEnergyShield")],
    ),
    always(
        "usePowerCharges",
        &[player_flag("Condition:UsePowerCharges")],
    ),
    always("overridePowerCharges", &[charges("PowerCharges")]),
    always(
        "useFrenzyCharges",
        &[player_flag("Condition:UseFrenzyCharges")],
    ),
    always("overrideFrenzyCharges", &[charges("FrenzyCharges")]),
    always(
        "useEnduranceCharges",
        &[player_flag("Condition:UseEnduranceCharges")],
    ),
    always("overrideEnduranceCharges", &[charges("EnduranceCharges")]),
    always(
        "multiplierCombo",
        &[player_base("Multiplier:ComboStacks").tags(&[T::IgnoreCond, COMBAT])],
    ),
    always(
        "skillPierceCount",
        &[player_base("PiercedCount").tags(&[EFFECTIVE])],
    ),
    always(
        "conditionEnemyFrozen",
        &[
            enemy_flag("Condition:Frozen").tags(&[EFFECTIVE]),
            enemy_flag("Condition:Immobilised").tags(&[EFFECTIVE]),
        ],
    ),
    always(
        "conditionEnemyArmourBroken",
        &[
            enemy_flag("Condition:ArmourFullyBroken")
                .source("ArmourBreak")
                .tags(&[EFFECTIVE]),
            enemy_flag("Condition:ArmourBrokenBelowZeroMax")
                .source("ArmourBreak")
                .tags(&[EFFECTIVE, BELOW_ZERO]),
            fixed(Enemy, "Armour", ModKind::Override, 0.0)
                .source("ArmourBreak")
                .tags(&[
                    T::Cond("ArmourFullyBroken"),
                    T::GlobalEffect(Some("Debuff"), Some("ArmourBreak")),
                    T::ActorCond(ActorLink::Enemy, "CanArmourBreakBelowZero", true),
                ]),
        ],
    ),
];

/// Every `configInput` read in src/Modules/Calc*.lua @ 868135ae, by variable.
pub(super) static DIRECT_READS: &[DirectRead] = &[
    read("ailmentMode", "CalcOffence:6012", Reacts::Differs),
    read(
        "ChanceToIgnoreEnemyPhysicalDamageReductionMode",
        "CalcOffence:4467",
        Reacts::Differs,
    ),
    read(
        "conditionLowEnergyShield",
        "CalcDefence:1479,1483",
        Reacts::Set,
    ),
    read("conditionLowLife", "CalcDefence:2831,2853", Reacts::Set),
    read(
        "cooldownMode",
        "CalcOffence:1959; CalcTriggers:769",
        Reacts::Differs,
    ),
    read(
        "DisableEHPGainOnBlock",
        "CalcDefence:3237,3272",
        Reacts::Set,
    ),
    read("EEIgnoreHitDamage", "CalcOffence:4594", Reacts::Set),
    read(
        "EHPUnluckyWorstOf",
        "CalcDefence:1087,1599,2203,3291,3378",
        Reacts::Differs,
    ),
    read("enemyCritChance", "CalcDefence:2250", Reacts::Differs),
    read("enemyCritDamage", "CalcDefence:2255", Reacts::Differs),
    read(
        "enemyDamageType",
        "CalcDefence:2199; CalcTriggers:363",
        Reacts::Differs,
    ),
    read(
        "enemyPhysicalDamage",
        "CalcDefence:2261,4017",
        Reacts::Differs,
    ),
    read(
        "enemyLightningDamage",
        "CalcDefence:2261,4017",
        Reacts::Differs,
    ),
    read("enemyColdDamage", "CalcDefence:2261,4017", Reacts::Differs),
    read("enemyFireDamage", "CalcDefence:2261,4017", Reacts::Differs),
    read("enemyChaosDamage", "CalcDefence:2261,4017", Reacts::Differs),
    read("enemyLightningPen", "CalcDefence:2262", Reacts::Differs),
    read("enemyColdPen", "CalcDefence:2262", Reacts::Differs),
    read("enemyFirePen", "CalcDefence:2262", Reacts::Differs),
    read(
        "enemyPhysicalOverwhelm",
        "CalcDefence:2263",
        Reacts::Differs,
    ),
    read(
        "enemyLightningResist",
        "CalcOffence:831",
        Reacts::Above(MAX_RESIST),
    ),
    read(
        "enemyColdResist",
        "CalcOffence:831",
        Reacts::Above(MAX_RESIST),
    ),
    read(
        "enemyFireResist",
        "CalcOffence:831",
        Reacts::Above(MAX_RESIST),
    ),
    read(
        "enemyChaosResist",
        "CalcOffence:831",
        Reacts::Above(MAX_RESIST),
    ),
    read("enemyDistance", "CalcActiveSkill:700", Reacts::Number),
    read("enemyIsBoss", "CalcOffence:6127", Reacts::Breakdown),
    read(
        "enemyLevel",
        "CalcDefence:1533-1573; CalcOffence:2933,5945",
        Reacts::Breakdown,
    ),
    read(
        "enemyMultiplierPvpDamage",
        "CalcDefence:3563",
        Reacts::Differs,
    ),
    read("enemySpeed", "CalcDefence:1631", Reacts::Differs),
    read("ignoreItemDisablers", "CalcSetup:1407", Reacts::Set),
    read("ignoreJewelLimits", "CalcSetup:1204,1322", Reacts::Set),
    read(
        "multiplierManaBurnStacks",
        "CalcPerform:1015,1020",
        Reacts::Differs,
    ),
    read(
        "multiplierPvpTvalueOverride",
        "CalcOffence:4879",
        Reacts::Differs,
    ),
    read("physMode", "CalcOffence:1485", Reacts::Differs),
    read(
        "PvpScaling",
        "CalcDefence:3561; CalcOffence:4872",
        Reacts::Differs,
    ),
    read(
        "repeatMode",
        "CalcOffence:1288-1365,3314,3978,3981",
        Reacts::Differs,
    ),
    read("resistancePenalty", "CalcSetup:988-990", Reacts::Engine),
    read("ruthlessSupportMode", "CalcOffence:3820", Reacts::Differs),
    read("TotemsSummoned", "CalcOffence:2092", Reacts::Differs),
];

/// `data.misc.EnemyMaxResist`: a resist input at or below it leaves the enemy's maximum resist.
const MAX_RESIST: &str = "EnemyMaxResist";

const fn read(var: &'static str, site: &'static str, reacts: Reacts) -> DirectRead {
    DirectRead { var, site, reacts }
}

pub(super) const COMBAT: T = T::Cond("Combat");
pub(super) const EFFECTIVE: T = T::Cond("Effective");
const BOSSES: When = When::In(&[
    Choice::Text("Boss"),
    Choice::Text("Pinnacle"),
    Choice::Text("Uber"),
]);
const PINNACLES: When = When::In(&[Choice::Text("Pinnacle"), Choice::Text("Uber")]);
const CONSECRATED_PATH: T = T::SkillName("Consecrated Path of Endurance", NameMatch::Exact, false);
const FLICKER_STRIKE: T = T::SkillName("Flicker Strike", NameMatch::Transfigured, false);
const VIGILANT_STRIKE: T = T::SkillName("Vigilant Strike", NameMatch::Exact, false);
const SPECTRE: T = T::SkillName("Spectre", NameMatch::Partial, true);
const COMPANION: T = T::SkillName("Companion", NameMatch::Partial, true);
const RELIC: T = T::SkillName("Summon Elemental Relic", NameMatch::Exact, true);
const BELOW_ZERO: T = T::ActorCond(ActorLink::Enemy, "CanArmourBreakBelowZero", false);

pub(super) const fn always(var: &'static str, mods: &'static [Spec]) -> Rule {
    Rule {
        var,
        values: Values::Any,
        always: Always::Mods(mods),
        groups: &[],
    }
}

const fn choices(var: &'static str, groups: &'static [Group]) -> Rule {
    Rule {
        var,
        values: Values::Any,
        always: Always::Mods(&[]),
        groups,
    }
}

const fn is(value: &'static str, mods: &'static [Spec]) -> Group {
    Group {
        when: When::Is(Choice::Text(value)),
        mods,
    }
}

const fn is_number(value: f64, mods: &'static [Spec]) -> Group {
    Group {
        when: When::Is(Choice::Number(value)),
        mods,
    }
}

/// `NewMod(name, kind, value, "Config")` on `side`'s list.
pub(super) const fn spec(side: ActorRef, name: &'static str, kind: ModKind, value: Val) -> Spec {
    Spec {
        side,
        name,
        kind,
        value,
        source: Src::Fixed("Config"),
        tags: &[],
    }
}

pub(super) const fn fixed(side: ActorRef, name: &'static str, kind: ModKind, value: f64) -> Spec {
    spec(side, name, kind, Val::Number(value))
}

pub(super) const fn player_flag(name: &'static str) -> Spec {
    spec(Player, name, ModKind::Flag, Val::True)
}

pub(super) const fn enemy_flag(name: &'static str) -> Spec {
    spec(Enemy, name, ModKind::Flag, Val::True)
}

/// A `BASE` mod of the value.
pub(super) const fn player_base(name: &'static str) -> Spec {
    spec(Player, name, ModKind::Base, scaled(None, 0.0, 1.0))
}

pub(super) const fn enemy_base(name: &'static str) -> Spec {
    spec(Enemy, name, ModKind::Base, scaled(None, 0.0, 1.0))
}

/// `(m_min(value, cap) + offset) * factor`.
const fn scaled(cap: Option<f64>, offset: f64, factor: f64) -> Val {
    Val::Input(Scale {
        cap,
        floor: None,
        offset,
        factor,
    })
}

/// `m_max(m_min(value, cap), floor)`.
const fn clamped(cap: f64, floor: f64) -> Val {
    Val::Input(Scale {
        cap: Some(cap),
        floor: Some(floor),
        offset: 0.0,
        factor: 1.0,
    })
}

impl Spec {
    pub(super) const fn tags(mut self, tags: &'static [T]) -> Self {
        self.tags = tags;
        self
    }

    pub(super) const fn source(mut self, source: &'static str) -> Self {
        self.source = Src::Fixed(source);
        self
    }

    const fn value(mut self, value: Val) -> Self {
        self.value = value;
        self
    }

    pub(super) const fn kind(mut self, kind: ModKind) -> Self {
        self.kind = kind;
        self
    }
}

const fn bypass_cooldown(skill: &'static [T]) -> Spec {
    fixed(Player, "CooldownRecovery", ModKind::Override, 0.0).tags(skill)
}

/// A Glorious Madness stack's debuff: `m_min(value, 10) * factor`, sourced by the stacks.
const fn touched(name: &'static str, factor: f64, stacks: &'static str) -> Spec {
    Spec {
        source: Src::Stacks(stacks),
        ..spec(Player, name, ModKind::Inc, scaled(Some(10.0), 0.0, factor)).tags(&[
            T::GlobalEffect(Some("Debuff"), None),
            T::Cond("AffectedByGloriousMadness"),
        ])
    }
}

const fn conflux(lightning: f64, cold: f64, fire: f64) -> [Spec; 3] {
    [
        conflux_effect("Multiplier:ElementalConfluxLightningEffect", lightning),
        conflux_effect("Multiplier:ElementalConfluxColdEffect", cold),
        conflux_effect("Multiplier:ElementalConfluxFireEffect", fire),
    ]
}

const fn conflux_effect(name: &'static str, value: f64) -> Spec {
    fixed(Player, name, ModKind::Base, value).tags(&[T::GlobalEffect(None, None)])
}

const fn enable_skill(tags: &'static [T]) -> Spec {
    spec(Player, "SkillData", ModKind::List, Val::EnableSkill).tags(tags)
}

const fn enemy_radius(radius: f64) -> Spec {
    fixed(Player, "EnemyRadius", ModKind::Base, radius)
}

const fn charges(name: &'static str) -> Spec {
    player_base(name).kind(ModKind::Override).tags(&[COMBAT])
}

/// The repeat mode's condition, on the player and, with no source, on its minions.
const fn repeat(condition: &'static str) -> [Spec; 2] {
    let minions = spec(
        Player,
        "MinionModifier",
        ModKind::List,
        Val::MinionFlag(condition),
    );
    [
        player_flag(condition),
        Spec {
            source: Src::None,
            ..minions
        },
    ]
}

/// A unique enemy's mod, sourced `Unique`.
const fn unique(name: &'static str, kind: ModKind, value: f64) -> Spec {
    fixed(Enemy, name, kind, value)
        .source("Unique")
        .tags(&[EFFECTIVE])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direct_reads_name_each_variable_once_with_a_calc_module_site() {
        for (index, read) in DIRECT_READS.iter().enumerate() {
            assert!(read.site.starts_with("Calc"), "{read:?}");
            let later = DIRECT_READS.get(index + 1..).unwrap_or_default();
            assert!(later.iter().all(|other| other.var != read.var), "{read:?}");
        }
    }
}
