//! The modelled options' `apply` functions, as [`Rule`]s.

// Behaviour reference: src/Modules/ConfigOptions.lua configSettings § apply functions @ 868135ae

use tc_core::model::{ActorLink, ModKind, NameMatch};

use super::rules::{
    Always, Choice, Compare, Datum, DirectRead, Group, Reacts, Rule, Scale, Spec, Src, T, Val,
    Values, When,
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
    always(
        "arcLightningInfused",
        &[player_flag("Condition:ArcLightningInfused")
            .tags(&[T::NotCond("CannotConsumeInfusion")])],
    ),
    always(
        "bladestormInBloodstorm",
        &[player_flag("Condition:BladestormInBloodstorm").tags(&[BLADESTORM])],
    ),
    always(
        "bladestormInSandstorm",
        &[player_flag("Condition:BladestormInSandstorm").tags(&[BLADESTORM])],
    ),
    always(
        "ColdSnapBypassCD",
        &[bypass_cooldown(&[T::SkillName(
            "Cold Snap",
            NameMatch::Transfigured,
            false,
        )])],
    ),
    always(
        "flameWallInfused",
        &[player_flag("Condition:FlameWallInfused").tags(&[T::Cond("FlameWallAddedDamage")])],
    ),
    always(
        "iceNovaCastOnFrostbolt",
        &[
            player_flag("Condition:CastOnFrostbolt").tags(&[T::SkillName(
                "Ice Nova of Frostbolts",
                NameMatch::Exact,
                false,
            )]),
        ],
    ),
    always(
        "perforateSpikeOverlap",
        &[
            player_base("Multiplier:PerforateSpikeOverlap").tags(&[T::SkillName(
                "Perforate",
                NameMatch::Transfigured,
                false,
            )]),
        ],
    ),
    always("risingTempestLightning", &[RISING_TEMPEST]),
    always("risingTempestCold", &[RISING_TEMPEST]),
    always("risingTempestFire", &[RISING_TEMPEST]),
    always(
        "siphoningTrapAffectedEnemies",
        &[
            player_base("Multiplier:EnemyAffectedBySiphoningTrap"),
            player_flag("Condition:SiphoningTrapSiphoning"),
        ],
    ),
    always(
        "vortexCastOnFrostbolt",
        &[
            player_flag("Condition:CastOnFrostbolt").tags(&[T::SkillName(
                "Vortex of Projection",
                NameMatch::Exact,
                false,
            )]),
        ],
    ),
    always(
        "multiplierWarcryPower",
        &[player_base("WarcryPower").kind(ModKind::Override)],
    ),
    always(
        "whirlwindBuffCold",
        &[
            player_flag("Condition:WhirlwindBuffCold").tags(&[COMBAT]),
            enemy_flag("Condition:Chilled").tags(&[EFFECTIVE]),
        ],
    ),
    always(
        "whirlwindBuffFire",
        &[
            player_flag("Condition:WhirlwindBuffFire").tags(&[COMBAT]),
            enemy_flag("Condition:Ignited").tags(&[EFFECTIVE]),
        ],
    ),
    always(
        "whirlwindBuffLightning",
        &[
            player_flag("Condition:WhirlwindBuffLightning").tags(&[COMBAT]),
            enemy_flag("Condition:Shocked").tags(&[EFFECTIVE]),
        ],
    ),
    always(
        "TotalSpectreLife",
        &[player_base("TotalSpectreLife").kind(ModKind::Override)],
    ),
    always(
        "TotalCompanionLife",
        &[player_base("TotalCompanionLife").kind(ModKind::Override)],
    ),
    always(
        "conditionSprinting",
        &[player_flag("Condition:Sprinting").tags(&[COMBAT, T::Cond("CanSprint")])],
    ),
    always(
        "buffLifetap",
        &[
            player_flag("Condition:Lifetap").tags(&[COMBAT]),
            fixed(Player, "FlaskLifeRecovery", ModKind::Inc, 20.0).source("Lifetap"),
        ],
    ),
    always(
        "buffVaalArcLuckyHits",
        &[player_flag("LuckyHits").tags(&[
            T::Conds(&["Combat", "CanBeLucky"]),
            T::SkillName("Arc", NameMatch::Transfigured, false),
        ])],
    ),
    always(
        "conditionShocked",
        &[
            player_flag("Condition:Shocked").tags(&[COMBAT]),
            fixed(Player, "DamageTaken", ModKind::Inc, 15.0)
                .source("Shock")
                .tags(&[T::Cond("Shocked")]),
        ],
    ),
    always(
        "multiplierChannelling",
        &recently("Multiplier:ChannellingTime", "Condition:Channelling"),
    ),
    always(
        "multiplierKilledRecently",
        &recently("Multiplier:EnemyKilledRecently", "Condition:KilledRecently"),
    ),
    always(
        "multiplierTotemsKilledRecently",
        &recently(
            "Multiplier:EnemyKilledByTotemsRecently",
            "Condition:TotemsKilledRecently",
        ),
    ),
    always(
        "multiplierMinionsKilledRecently",
        &recently(
            "Multiplier:EnemyKilledByMinionsRecently",
            "Condition:MinionsKilledRecently",
        ),
    ),
    always(
        "conditionInDodgeRoll",
        &[player_flag("Condition:InDodgeRoll").tags(&[COMBAT, T::NotCond("CannotDodgeRoll")])],
    ),
    always(
        "multiplierSkillUsedRecently",
        &recently(
            "Multiplier:SkillUsedRecently",
            "Condition:UsedSkillRecently",
        ),
    ),
    always(
        "multiplierHitsSuppressedRecently",
        &recently(
            "Multiplier:HitsSuppressedRecently",
            "Condition:SuppressedRecently",
        ),
    ),
    always(
        "multiplierCorpseConsumedRecently",
        &recently(
            "Multiplier:CorpseConsumedRecently",
            "Condition:ConsumedCorpseRecently",
        ),
    ),
    always(
        "multiplierEnduranceChargesLostRecently",
        &recently(
            "Multiplier:EnduranceChargesLostRecently",
            "Condition:LostEnduranceChargeInPast8Sec",
        ),
    ),
    always(
        "multiplierImpalesOnEnemy",
        &[enemy_base("Multiplier:ImpaleStacks").tags(&[COMBAT])],
    ),
    always(
        "EverlastingSacrifice",
        &[
            everlasting("ElementalResistMax"),
            everlasting("ChaosResistMax"),
        ],
    ),
    always(
        "multiplierBoltsReloadedPer6Seconds",
        &[player_base("Multiplier:BoltsReloadedPastSixSeconds")
            .kind(ModKind::Override)
            .tags(&[EFFECTIVE])],
    ),
    always(
        "multiplierBoltsReloadedPer8Seconds",
        &[player_base("Multiplier:BoltsReloadedPastEightSeconds")
            .kind(ModKind::Override)
            .tags(&[EFFECTIVE])],
    ),
    always(
        "multiplierBleedsOnEnemy",
        &[enemy_base("Multiplier:BleedStacks").tags(&[COMBAT])],
    ),
    always(
        "overrideBuffBlinded",
        &[enemy_base("BlindEffect")
            .kind(ModKind::Override)
            .tags(&[T::GlobalEffect(Some("Buff"), None)])],
    ),
    always(
        "conditionScorchedEffect",
        &[enemy_base("ScorchVal").tags(&[T::Cond("ScorchedConfig")])],
    ),
    always(
        "multiplierChilledByYouSeconds",
        &[
            enemy_base("Multiplier:ChilledByYouSeconds").tags(&[COMBAT]),
            enemy_flag("Condition:ChilledByYou").tags(&[EFFECTIVE]),
        ],
    ),
    always(
        "conditionEnemyChilledEffect",
        &[enemy_base("ChillVal")
            .source("Chill")
            .tags(&[T::Cond("ChilledConfig")])],
    ),
    always(
        "multiplierFrozenByYouSeconds",
        &[
            enemy_base("Multiplier:FrozenByYouSeconds").tags(&[COMBAT]),
            enemy_flag("Condition:FrozenByYou").tags(&[EFFECTIVE]),
        ],
    ),
    always(
        "conditionBrittleEffect",
        &[enemy_base("BrittleVal").tags(&[T::Cond("BrittleConfig")])],
    ),
    always(
        "conditionShockEffect",
        &[enemy_base("ShockVal")
            .source("Shock")
            .tags(&[T::Cond("ShockedConfig")])],
    ),
    always(
        "conditionSapEffect",
        &[enemy_base("SapVal")
            .source("Sap")
            .tags(&[T::Cond("SappedConfig")])],
    ),
    always(
        "conditionEnemyFireExposure",
        &[fixed(Enemy, "FireExposure", ModKind::Base, 20.0).tags(&[
            EFFECTIVE,
            T::ActorCond(ActorLink::Enemy, "CanApplyFireExposure", false),
        ])],
    ),
    always(
        "conditionEnemyColdExposure",
        &[fixed(Enemy, "ColdExposure", ModKind::Base, 20.0).tags(&[
            EFFECTIVE,
            T::ActorCond(ActorLink::Enemy, "CanApplyColdExposure", false),
        ])],
    ),
    always(
        "conditionEnemyLightningExposure",
        &[
            fixed(Enemy, "LightningExposure", ModKind::Base, 20.0).tags(&[
                EFFECTIVE,
                T::ActorCond(ActorLink::Enemy, "CanApplyLightningExposure", false),
            ]),
        ],
    ),
    always(
        "conditionEnemyOnProfaneGround",
        &[
            enemy_flag("Condition:OnProfaneGround").tags(&[EFFECTIVE]),
            fixed(Enemy, "CurseEffectOnSelf", ModKind::Inc, 10.0).tags(&[PROFANE]),
            fixed(Enemy, "SelfCritChance", ModKind::Inc, 100.0).tags(&[PROFANE]),
        ],
    ),
    always(
        "enemyConditionHitByFireDamage",
        &[enemy_flag("Condition:HitByFireDamage")],
    ),
    always(
        "enemyConditionHitByColdDamage",
        &[enemy_flag("Condition:HitByColdDamage")],
    ),
    always(
        "enemyConditionHitByLightningDamage",
        &[enemy_flag("Condition:HitByLightningDamage")],
    ),
    always("conditionEnemyFireResZero", &[res_zero("FireResist")]),
    always("conditionEnemyColdResZero", &[res_zero("ColdResist")]),
    always(
        "conditionEnemyLightningResZero",
        &[res_zero("LightningResist")],
    ),
    always(
        "enemyPhysicalReduction",
        &[enemy_base("PhysicalDamageReduction").source("EnemyConfig")],
    ),
    always("enemyBlockChance", &[enemy_base("BlockChance")]),
    always(
        "enemyMultiplierPvpDamage",
        &[enemy_base("MultiplierPvpDamage")],
    ),
    always(
        "multiplierCorrosionStackCount",
        &[
            enemy_base("Multiplier:CorrosionStack").tags(&[EFFECTIVE]),
            corrosion("Armour", -5000.0),
            corrosion("Evasion", -1000.0),
        ],
    ),
    always(
        "guardAmount",
        &[
            fixed(Player, "GuardAbsorbRate", ModKind::Base, 100.0).tags(&[COMBAT]),
            player_base("GuardAbsorbLimit")
                .kind(ModKind::Max)
                .tags(&[COMBAT]),
        ],
    ),
    always(
        "overrideCruelty",
        &[player_base("Cruelty")
            .kind(ModKind::Override)
            .value(scaled(Some(40.0), 0.0, 1.0))
            .tags(&[COMBAT])],
    ),
    always(
        "stoicismSeconds",
        &[
            player_flag("Condition:UsingStoicism"),
            player_base("Multiplier:StoicismSeconds").value(clamped(20.0, 0.0)),
            fixed(Player, "Multiplier:StoicismCap", ModKind::Base, 20.0),
        ],
    ),
    always(
        "raiseSpidersSpiderCount",
        &[player_base("Multiplier:RaisedSpider").value(scaled(Some(20.0), 0.0, 1.0))],
    ),
    always(
        "configSpectralWolfCount",
        &[player_base("Multiplier:SpectralWolfCount").value(scaled(Some(10.0), 0.0, 1.0))],
    ),
    always(
        "configMistRavenCount",
        &[player_base("Multiplier:MistRavenCount").value(scaled(Some(30.0), 0.0, 1.0))],
    ),
    always(
        "shardsConsumed",
        &[player_base("Multiplier:SteelShardConsumed").value(scaled(Some(12.0), 0.0, 1.0))],
    ),
    always(
        "configResonanceCount",
        &[player_base("Multiplier:ResonanceCount").value(clamped(300.0, 0.0))],
    ),
    always(
        "whirlwindStages",
        &[
            player_base("Multiplier:WhirlwindStageAfterFirst")
                .value(scaled(Some(4.0), -1.0, 1.0))
                .tags(&[COMBAT]),
            player_base("Multiplier:WhirlwindStages")
                .value(scaled(Some(4.0), 0.0, 1.0))
                .tags(&[COMBAT]),
        ],
    ),
    always(
        "multiplierWoCExpiredDuration",
        &[player_base("Multiplier:WoCDurationExpired")
            .value(scaled(Some(100.0), 0.0, 1.0))
            .tags(&[EFFECTIVE])],
    ),
    always(
        "enemyRadius",
        &[player_base("EnemyRadius")
            .kind(ModKind::Override)
            .value(floored(1.0))],
    ),
    always(
        "multiplierDefiance",
        &[player_base("Multiplier:Defiance")
            .value(scaled(Some(10.0), 0.0, 1.0))
            .tags(&[COMBAT])],
    ),
    always(
        "TotemsSummoned",
        &[
            player_base("TotemsSummoned")
                .kind(ModKind::Override)
                .tags(&[COMBAT]),
            compared("Condition:HaveTotem", Compare::AtLeast),
        ],
    ),
    always(
        "multiplierNearbyEnemies",
        &[
            player_base("Multiplier:NearbyEnemies").tags(&[COMBAT]),
            compared("Condition:OnlyOneNearbyEnemy", Compare::Equal),
        ],
    ),
    always(
        "multiplierNearbyRareOrUniqueEnemies",
        &[
            player_base("Multiplier:NearbyRareOrUniqueEnemies").tags(&[COMBAT]),
            player_base("Multiplier:NearbyEnemies").tags(&[COMBAT]),
            compared(
                "Condition:AtMostOneNearbyRareOrUniqueEnemy",
                Compare::AtMost,
            ),
            Spec {
                side: Enemy,
                ..compared("Condition:NearbyRareOrUniqueEnemy", Compare::AtLeast)
            },
        ],
    ),
    always(
        "multiplierBeenHitRecently",
        &[
            player_base("Multiplier:BeenHitRecently").tags(&[COMBAT]),
            compared("Condition:BeenHitRecently", Compare::AtLeast),
        ],
    ),
    always(
        "multiplierFragileRegrowth",
        &[player_base("Multiplier:FragileRegrowthCount")
            .value(scaled(Some(10.0), 0.0, 1.0))
            .tags(&[COMBAT])],
    ),
    always(
        "multiplierPvpDamage",
        &[player_base("PvpDamageMultiplier")
            .kind(ModKind::More)
            .value(scaled(None, -100.0, 1.0))],
    ),
    always(
        "multiplierHazardsTriggeredRecently",
        &[player_base("Multiplier:HazardsTriggeredRecently")
            .value(floored(0.0))
            .tags(&[COMBAT])],
    ),
    always(
        "multiplierHazardsTriggeredPast8s",
        &[player_base("Multiplier:HazardsTriggeredPast8s")
            .value(floored(0.0))
            .tags(&[COMBAT])],
    ),
    always(
        "multiplierIncisionStackCount",
        &[enemy_base("Multiplier:IncisionStack")
            .value(scaled(Some(10.0), 0.0, 1.0))
            .tags(&[EFFECTIVE])],
    ),
    always(
        "multiplierFaerieFireStackCount",
        &[enemy_base("Multiplier:FaerieFireStack")
            .value(scaled(Some(10.0), 0.0, 1.0))
            .tags(&[EFFECTIVE])],
    ),
    always(
        "multiplierWitheredStackCount",
        &[enemy_base("Multiplier:WitheredStack")
            .value(clamped(10.0, 0.0))
            .tags(&[EFFECTIVE])],
    ),
    always(
        "HoarfrostStacks",
        &[enemy_base("HoarfrostFreezeDuration")
            .kind(ModKind::Inc)
            .value(scaled(None, 0.0, 20.0))
            .tags(&[EFFECTIVE])],
    ),
    Rule {
        var: "conditionStationary",
        values: Values::OrBoolean,
        always: Always::Mods(&[player_base("Multiplier:StationarySeconds").value(floored(0.0))]),
        groups: &[Group {
            when: When::Above(0.0),
            mods: &[player_flag("Condition:Stationary")],
        }],
    },
    always("detonateDeadCorpseLife", &[skill_data("corpseLife", INPUT)]),
    always(
        "minionsConditionFullLife",
        &[minion(&player_flag("Condition:FullLife"))],
    ),
    always(
        "minionsConditionFullEnergyShield",
        &[minion(&player_flag("Condition:FullEnergyShield"))],
    ),
    always(
        "aspectOfTheSpiderWebStacks",
        &[spec(
            Player,
            "ExtraSkillMod",
            ModKind::List,
            Val::Nested(&player_base("Multiplier:SpiderWebApplyStack").unsourced()),
        )
        .tags(&[T::SkillName(
            "Aspect of the Spider",
            NameMatch::Exact,
            false,
        )])],
    ),
    always(
        "darkPactSkeletonLife",
        &[skill_data("skeletonLife", INPUT).tags(&[T::SkillName(
            "Dark Pact",
            NameMatch::Exact,
            false,
        )])],
    ),
    always(
        "hoaOverkill",
        &[skill_data("hoaOverkill", INPUT).tags(&[T::SkillName(
            "Herald of Ash",
            NameMatch::Exact,
            false,
        )])],
    ),
    always(
        "manabondMissingUnreservedManaPercentage",
        &[skill_data(
            "ManabondMissingUnreservedManaPercentage",
            Datum::Input(clamp(100.0, 0.0)),
        )
        .tags(&[T::SkillName("Manabond", NameMatch::Exact, false)])],
    ),
    always(
        "raiseSpectreBladeVortexBladeCount",
        &[
            skill_data("dpsMultiplier", INPUT)
                .tags(&[T::SkillId("DemonModularBladeVortexSpectre")]),
            skill_data("dpsMultiplier", INPUT).tags(&[T::SkillId("GhostPirateBladeVortexSpectre")]),
        ],
    ),
    always(
        "raiseSpectreEnableSummonedUrsaRallyingCry",
        &[enable(true, &[T::SkillId("DropBearSummonedRallyingCry")])],
    ),
    always(
        "raiseSpectreEnableSlashingHorrorEnrage",
        &[enable(
            false,
            &[T::SkillId("AzmeriDualStrikeDemonFireEnrage")],
        )],
    ),
    always(
        "raiseSpectreEnableSanguimancerDemonLowLife",
        &[enable(
            false,
            &[T::SkillId("ABTTAzmeriShepherdSpellDamage")],
        )],
    ),
    always(
        "ShrapnelBallistaProjectileOverlap",
        &[
            skill_data("ShrapnelBallistaProjectileOverlap", INPUT).tags(&[T::SkillName(
                "Shrapnel Ballista",
                NameMatch::Transfigured,
                false,
            )]),
        ],
    ),
    always(
        "stormRainBeamOverlap",
        &[
            skill_data("beamOverlapMultiplier", INPUT).tags(&[T::SkillName(
                "Storm Rain",
                NameMatch::Exact,
                false,
            )]),
        ],
    ),
    always(
        "stormRainActiveArrows",
        &[
            skill_data("activeArrowMultiplier", INPUT).tags(&[T::SkillName(
                "Storm Rain of the Conduit",
                NameMatch::Exact,
                false,
            )]),
        ],
    ),
    always(
        "summonLightningGolemEnableWrath",
        &[enable(true, &[T::SkillId("LightningGolemWrath")])],
    ),
    always(
        "summonReaperConsumeRecently",
        &[enable(true, &[T::SkillId("ReaperConsumeMinionForBuff")])],
    ),
    always(
        "tornadoShotSecondaryHitChance",
        &[
            skill_data("tornadoShotSecondaryHitChance", INPUT).tags(&[T::SkillName(
                "Tornado Shot",
                NameMatch::Exact,
                false,
            )]),
        ],
    ),
    always(
        "toxicRainPodOverlap",
        &[
            skill_data("podOverlapMultiplier", INPUT).tags(&[T::SkillName(
                "Toxic Rain",
                NameMatch::Transfigured,
                false,
            )]),
        ],
    ),
    always(
        "MoltenShellDamageMitigated",
        &[skill_data("MoltenShellDamageMitigated", INPUT).tags(&[MOLTEN_SHELL])],
    ),
    always(
        "VaalMoltenShellDamageMitigated",
        &[skill_data("VaalMoltenShellDamageMitigated", INPUT).tags(&[MOLTEN_SHELL])],
    ),
    always(
        "minionsUsePowerCharges",
        &[minion(&player_flag("UsePowerCharges").tags(&[COMBAT]))],
    ),
    always(
        "minionsUseFrenzyCharges",
        &[minion(&player_flag("UseFrenzyCharges").tags(&[COMBAT]))],
    ),
    always(
        "minionsUseEnduranceCharges",
        &[minion(&player_flag("UseEnduranceCharges").tags(&[COMBAT]))],
    ),
    always(
        "minionsOverridePowerCharges",
        &[minion(&charges("PowerCharges"))],
    ),
    always(
        "minionsOverrideFrenzyCharges",
        &[minion(&charges("FrenzyCharges"))],
    ),
    always(
        "minionsOverrideEnduranceCharges",
        &[minion(&charges("EnduranceCharges"))],
    ),
    always(
        "minionBuffOnslaught",
        &[minion(&player_flag("Condition:Onslaught").tags(&[COMBAT])).unsourced()],
    ),
    always(
        "minionbuffUnholyMight",
        &[minion(&player_flag("Condition:UnholyMight").tags(&[COMBAT])).unsourced()],
    ),
    always(
        "minionbuffChaoticMight",
        &[minion(&player_flag("Condition:ChaoticMight").tags(&[COMBAT])).unsourced()],
    ),
    always(
        "multiplierMinionRage",
        &[minion(&player_base("Multiplier:RageStack").tags(&[
            T::IgnoreCond,
            COMBAT,
            T::Cond("CanGainRage"),
        ]))],
    ),
    always(
        "minionsConditionLeechingEnergyShield",
        &[
            minion(&player_flag("Condition:LeechingEnergyShield")),
            minion(&player_flag("Condition:Leeching")),
        ],
    ),
    choices(
        "lifeRegenMode",
        &[
            is("AVERAGE", &[player_flag("Condition:LifeRegenBurstAvg")]),
            is("FULL", &[player_flag("Condition:LifeRegenBurstFull")]),
        ],
    ),
    choices(
        "armourCalculationMode",
        &[
            is("MAX", &[player_flag("Condition:ArmourMax")]),
            is("AVERAGE", &[player_flag("Condition:ArmourAvg")]),
        ],
    ),
    choices(
        "warcryMode",
        &[is("MAX", &[player_flag("Condition:WarcryMaxHit")])],
    ),
    choices(
        "plagueBearerState",
        &[
            is("INC", &[player_flag("Condition:PlagueBearerIncubating")]),
            is("INF", &[player_flag("Condition:PlagueBearerInfecting")]),
        ],
    ),
    choices(
        "prideEffect",
        &[is("MAX", &[player_flag("Condition:PrideMaxEffect")])],
    ),
    choices(
        "bloodSandStance",
        &[is("SAND", &[player_flag("Condition:SandStance")])],
    ),
    choices(
        "buffPendulum",
        &[
            is(
                "AREA",
                &[combat_flag("Condition:PendulumOfDestructionAreaOfEffect")],
            ),
            is(
                "DAMAGE",
                &[combat_flag(
                    "Condition:PendulumOfDestructionElementalDamage",
                )],
            ),
        ],
    ),
    choices(
        "buffConflux",
        &[
            Group {
                when: When::In(&[Choice::Text("CHILLING"), ALL]),
                mods: &[combat_flag("Condition:ChillingConflux")],
            },
            Group {
                when: When::In(&[Choice::Text("SHOCKING"), ALL]),
                mods: &[combat_flag("Condition:ShockingConflux")],
            },
            Group {
                when: When::In(&[Choice::Text("IGNITING"), ALL]),
                mods: &[combat_flag("Condition:IgnitingConflux")],
            },
        ],
    ),
    choices(
        "buffHeartstopper",
        &[
            is("HIT", &[combat_flag("Condition:HeartstopperHIT")]),
            is("DOT", &[combat_flag("Condition:HeartstopperDOT")]),
            is("AVERAGE", &[combat_flag("Condition:HeartstopperAVERAGE")]),
        ],
    ),
    choices(
        "deliriousPercentage",
        &[
            is("20Percent", &delirium(-16.0, 6.0, "20% Delirious")),
            is("40Percent", &delirium(-32.0, 12.0, "40% Delirious")),
            is("60Percent", &delirium(-48.0, 18.0, "60% Delirious")),
            is("80Percent", &delirium(-64.0, 24.0, "80% Delirious")),
            is("100Percent", &delirium(-80.0, 30.0, "100% Delirious")),
        ],
    ),
    Rule {
        var: "highestDamageType",
        values: Values::Only(&[
            Choice::Text("NONE"),
            Choice::Text("Physical"),
            Choice::Text("Lightning"),
            Choice::Text("Cold"),
            Choice::Text("Fire"),
            Choice::Text("Chaos"),
        ]),
        always: Always::Mods(&[]),
        groups: &[
            is(
                "Physical",
                &[
                    player_flag("Condition:PhysicalIsHighestDamageType"),
                    HIGHEST,
                ],
            ),
            is(
                "Lightning",
                &[
                    player_flag("Condition:LightningIsHighestDamageType"),
                    HIGHEST,
                ],
            ),
            is(
                "Cold",
                &[player_flag("Condition:ColdIsHighestDamageType"), HIGHEST],
            ),
            is(
                "Fire",
                &[player_flag("Condition:FireIsHighestDamageType"), HIGHEST],
            ),
            is(
                "Chaos",
                &[player_flag("Condition:ChaosIsHighestDamageType"), HIGHEST],
            ),
        ],
    },
    Rule {
        var: "conditionUnravelling",
        values: Values::Only(&[
            Choice::Text("Cold"),
            Choice::Text("Fire"),
            Choice::Text("Lightning"),
        ]),
        always: Always::Mods(&[]),
        groups: &[
            is("Cold", &[player_flag("Condition:ColdUnravel")]),
            is("Fire", &[player_flag("Condition:FireUnravel")]),
            is("Lightning", &[player_flag("Condition:LightningUnravel")]),
        ],
    },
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

    const fn unsourced(mut self) -> Self {
        self.source = Src::None;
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

const BLADESTORM: T = T::SkillName("Bladestorm", NameMatch::Transfigured, false);
const PROFANE: T = T::Cond("OnProfaneGround");
const RISING_TEMPEST: Spec = fixed(
    Player,
    "Multiplier:DifferentElementalSkillUsedRecently",
    ModKind::Base,
    1.0,
);

const fn floored(floor: f64) -> Val {
    Val::Input(Scale {
        cap: None,
        floor: Some(floor),
        offset: 0.0,
        factor: 1.0,
    })
}

const fn combat_flag(name: &'static str) -> Spec {
    player_flag(name).tags(&[COMBAT])
}

const fn recently(multiplier: &'static str, condition: &'static str) -> [Spec; 2] {
    [
        player_base(multiplier).tags(&[COMBAT]),
        combat_flag(condition),
    ]
}

const fn compared(name: &'static str, compare: Compare) -> Spec {
    player_flag(name)
        .value(Val::Compare(compare, 1.0))
        .tags(&[COMBAT])
}

const fn everlasting(name: &'static str) -> Spec {
    fixed(Player, name, ModKind::Base, 5.0).tags(&[COMBAT, T::Cond("EverlastingSacrifice")])
}

const fn res_zero(name: &'static str) -> Spec {
    fixed(Enemy, name, ModKind::Override, 0.0).tags(&[
        EFFECTIVE,
        T::ActorCond(ActorLink::Enemy, "HaveTrickstersSmile", false),
    ])
}

const fn corrosion(name: &'static str, value: f64) -> Spec {
    fixed(Enemy, name, ModKind::Base, value)
        .source("Corrosion")
        .tags(&[
            T::Multiplier("CorrosionStack"),
            T::ActorCond(ActorLink::Enemy, "CanCorrode", false),
        ])
}

const MOLTEN_SHELL: T = T::SkillName("Molten Shell", NameMatch::Exact, false);
const HIGHEST: Spec = player_flag("IsHighestDamageTypeOVERRIDE");
const ALL: Choice = Choice::Text("ALL");
const INPUT: Datum = Datum::Input(Scale {
    cap: None,
    floor: None,
    offset: 0.0,
    factor: 1.0,
});

const fn clamp(cap: f64, floor: f64) -> Scale {
    Scale {
        cap: Some(cap),
        floor: Some(floor),
        offset: 0.0,
        factor: 1.0,
    }
}

const fn skill_data(key: &'static str, datum: Datum) -> Spec {
    spec(
        Player,
        "SkillData",
        ModKind::List,
        Val::SkillData(key, datum),
    )
}

const fn enable(enabled: bool, skill: &'static [T]) -> Spec {
    skill_data("enable", Datum::Bool(enabled)).tags(skill)
}

const fn minion(nested: &'static Spec) -> Spec {
    spec(Player, "MinionModifier", ModKind::List, Val::Nested(nested))
}

const fn delirium(taken: f64, damage: f64, source: &'static str) -> [Spec; 2] {
    [
        fixed(Enemy, "DamageTaken", ModKind::More, taken).source(source),
        fixed(Enemy, "Damage", ModKind::Inc, damage).source(source),
    ]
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
    skill_data("enable", Datum::Bool(true)).tags(tags)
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
