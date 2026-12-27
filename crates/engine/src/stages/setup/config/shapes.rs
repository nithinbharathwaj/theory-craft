// Behaviour reference: src/Modules/ConfigOptions.lua configSettings § apply functions @ 868135ae

use tc_core::model::ModKind;

use super::options::{COMBAT, EFFECTIVE, enemy_base, enemy_flag, player_base, player_flag};
use super::rules::{Always, Rule, Spec, Values};

type Row = (&'static str, &'static [&'static str]);

const NAMED: &str = "";

pub(super) fn rule(var: &str) -> Option<Rule> {
    SHAPED.iter().find_map(|&(shape, rows)| {
        let &(var, names) = rows.iter().find(|(name, _)| *name == var)?;
        Some(Rule {
            var,
            values: Values::Any,
            always: Always::Each(names, shape),
            groups: &[],
        })
    })
}

static SHAPED: &[(Spec, &[Row])] = &[
    (COMBAT_FLAG, COMBAT_FLAGS),
    (FLAG, FLAGS),
    (ENEMY_FLAG, ENEMY_FLAGS),
    (BASE, BASES),
    (COMBAT_BASE, COMBAT_BASES),
    (COMBAT_OVERRIDE, COMBAT_OVERRIDES),
    (EFFECTIVE_FLAG, EFFECTIVE_FLAGS),
    (ENEMY_BASE, ENEMY_BASES),
    (EFFECTIVE_BASE, EFFECTIVE_BASES),
];

const COMBAT_FLAG: Spec = player_flag(NAMED).tags(&[COMBAT]);

const FLAG: Spec = player_flag(NAMED);

const ENEMY_FLAG: Spec = enemy_flag(NAMED).tags(&[EFFECTIVE]);

const BASE: Spec = player_base(NAMED);

const COMBAT_BASE: Spec = player_base(NAMED).tags(&[COMBAT]);

const COMBAT_OVERRIDE: Spec = player_base(NAMED).kind(ModKind::Override).tags(&[COMBAT]);

const EFFECTIVE_FLAG: Spec = player_flag(NAMED).tags(&[EFFECTIVE]);

const ENEMY_BASE: Spec = enemy_base(NAMED).tags(&[EFFECTIVE]);

const EFFECTIVE_BASE: Spec = player_base(NAMED).tags(&[EFFECTIVE]);

#[rustfmt::skip]
static COMBAT_FLAGS: &[Row] = &[
    ("conditionSummonedSpectreInPast8Sec", &["Condition:SummonedSpectreInPast8Sec"]),
    ("conditionSummonedZombieInPast8Sec", &["Condition:SummonedZombieInPast8Sec"]),
    ("conditionEmpowered", &["Condition:Empowered"]),
    ("absolutionSkillDamageCountedOnce", &["Condition:AbsolutionSkillDamageCountedOnce"]),
    ("useSiphoningCharges", &["UseSiphoningCharges"]),
    ("useChallengerCharges", &["UseChallengerCharges"]),
    ("useBlitzCharges", &["UseBlitzCharges"]),
    ("useGhostShrouds", &["UseGhostShrouds"]),
    ("waitForMaxSeals", &["UseMaxUnleash"]),
    ("conditionFocused", &["Condition:Focused"]),
    ("buffQuicksandHourglass", &["Condition:QuicksandHourglass"]),
    ("buffPhasing", &["Condition:Phasing"]),
    ("conditionChangedStanceLastSecond", &["Condition:StanceChangeLastSecond"]),
    ("buffDivinity", &["Condition:Divinity"]),
    ("conditionLeeching", &["Condition:Leeching"]),
    ("conditionLeechingLife", &["Condition:LeechingLife", "Condition:Leeching"]),
    ("conditionLeechingEnergyShield", &["Condition:LeechingEnergyShield", "Condition:Leeching"]),
    ("conditionLeechingMana", &["Condition:LeechingMana", "Condition:Leeching"]),
    ("conditionUsingFlask", &["Condition:UsingFlask"]),
    ("conditionUsingLifeFlask", &["Condition:UsingLifeFlask", "Condition:UsingFlask"]),
    ("conditionUsingManaFlask", &["Condition:UsingManaFlask", "Condition:UsingFlask"]),
    ("conditionNoLifeFlaskUsesLeft", &["Condition:NoLifeFlaskUsesLeft"]),
    ("conditionUsingCharm", &["Condition:UsingCharm"]),
    ("conditionHaveTotem", &["Condition:HaveTotem"]),
    ("conditionSummonedTotemRecently", &["Condition:SummonedTotemRecently"]),
    ("conditionSummonedGolemInPast8Sec", &["Condition:SummonedGolemInPast8Sec"]),
    ("conditionSummonedGolemInPast10Sec", &["Condition:SummonedGolemInPast10Sec"]),
    ("conditionOnCausticGround", &["Condition:OnCausticGround"]),
    ("conditionOnFungalGround", &["Condition:OnFungalGround"]),
    ("conditionOnBurningGround", &["Condition:OnBurningGround", "Condition:Burning"]),
    ("conditionOnIgnitedGround", &["Condition:OnIgnitedGround", "Condition:Ignited"]),
    ("conditionOnShockedGround", &["Condition:OnShockedGround", "Condition:Shocked"]),
    ("conditionBurning", &["Condition:Burning"]),
    ("conditionIgnited", &["Condition:Ignited"]),
    ("conditionScorched", &["Condition:Scorched"]),
    ("conditionFrozen", &["Condition:Frozen"]),
    ("conditionBrittle", &["Condition:Brittle"]),
    ("conditionSapped", &["Condition:Sapped"]),
    ("conditionBleeding", &["Condition:Bleeding"]),
    ("conditionPoisoned", &["Condition:Poisoned"]),
    ("conditionSurrounded", &["Condition:Surrounded"]),
    ("conditionOpeningBlow", &["Condition:OpeningBlow"]),
    ("conditionHitRecently", &["Condition:HitRecently"]),
    ("conditionHitSpellRecently", &["Condition:HitSpellRecently", "Condition:HitRecently"]),
    ("conditionHitMeleeRecently", &["Condition:HitMeleeRecently", "Condition:HitRecently"]),
    ("conditionHitProjectileRecently", &[
        "Condition:HitProjectileRecently",
        "Condition:HitRecently",
    ]),
    ("conditionCritRecently", &[
        "Condition:CritRecently",
        "Condition:SkillCritRecently",
        "Condition:CritInPast8Sec",
    ]),
    ("conditionCritInPast8Sec", &["Condition:CritInPast8Sec"]),
    ("conditionSkillCritRecently", &["Condition:SkillCritRecently", "Condition:CritInPast8Sec"]),
    ("conditionCritWithHeraldSkillRecently", &[
        "Condition:CritWithHeraldSkillRecently",
        "Condition:SkillCritRecently",
        "Condition:CritInPast8Sec",
    ]),
    ("conditionNonCritRecently", &["Condition:NonCritRecently"]),
    ("LostNonVaalBuffRecently", &["Condition:LostNonVaalBuffRecently"]),
    ("conditionChannelling", &["Condition:Channelling"]),
    ("conditionHitRecentlyWithWeapon", &["Condition:HitRecentlyWithWeapon"]),
    ("conditionKilledRecently", &["Condition:KilledRecently"]),
    ("conditionKilledLast3Seconds", &["Condition:KilledLast3Seconds"]),
    ("conditionKilledPoisonedLast2Seconds", &["Condition:KilledPoisonedLast2Seconds"]),
    ("conditionKilledShockedLast3Seconds", &["Condition:KilledShockedLast3Seconds"]),
    ("conditionKilledTauntedEnemyRecently", &["Condition:KilledTauntedEnemyRecently"]),
    ("conditionTotemsNotSummonedInPastTwoSeconds", &["Condition:NoSummonedTotemsInPastTwoSeconds"]),
    ("conditionTotemsKilledRecently", &["Condition:TotemsKilledRecently"]),
    ("conditionTotemsHitRecently", &["Condition:TotemsHitRecently"]),
    ("conditionTotemsHitSpellRecently", &[
        "Condition:TotemsHitSpellRecently",
        "Condition:TotemsHitRecently",
    ]),
    ("conditionUsedBrandRecently", &["Condition:UsedBrandRecently"]),
    ("conditionMinionsKilledRecently", &["Condition:MinionsKilledRecently"]),
    ("conditionMinionsDiedRecently", &["Condition:MinionsDiedRecently"]),
    ("conditionKilledAffectedByDoT", &["Condition:KilledAffectedByDotRecently"]),
    ("conditionFrozenEnemyRecently", &["Condition:FrozenEnemyRecently"]),
    ("conditionChilledEnemyRecently", &["Condition:ChilledEnemyRecently"]),
    ("conditionShatteredEnemyRecently", &["Condition:ShatteredEnemyRecently"]),
    ("conditionIgnitedEnemyRecently", &["Condition:IgnitedEnemyRecently"]),
    ("conditionShockedEnemyRecently", &["Condition:ShockedEnemyRecently"]),
    ("conditionStunnedEnemyRecently", &["Condition:StunnedEnemyRecently"]),
    ("conditionPinnedEnemyRecently", &["Condition:PinnedEnemyRecently"]),
    ("conditionStunnedRecently", &["Condition:StunnedRecently", "Condition:BeenHitRecently"]),
    ("conditionShapeshiftToAnimal", &["Condition:ShapeshiftToAnimal"]),
    ("conditionShapeshiftToHuman", &["Condition:ShapeshiftToHuman"]),
    ("conditionInfusionConsumedRecently", &["Condition:InfusionConsumedRecently"]),
    ("conditionInStealth", &["Condition:InStealth"]),
    ("conditionStealthBrokenRecently", &["Condition:StealthBrokenRecently"]),
    ("conditionReadied", &["Condition:Readied"]),
    ("conditionBeenHitRecently", &["Condition:BeenHitRecently"]),
    ("conditionBeenHitByAttackRecently", &["Condition:BeenHitByAttackRecently"]),
    ("conditionBeenCritRecently", &["Condition:BeenCritRecently"]),
    ("conditionConsumed12SteelShardsRecently", &["Condition:Consumed12SteelShardsRecently"]),
    ("conditionGainedPowerChargeRecently", &["Condition:GainedPowerChargeRecently"]),
    ("conditionGainedFrenzyChargeRecently", &["Condition:GainedFrenzyChargeRecently"]),
    ("conditionBeenSavageHitRecently", &[
        "Condition:BeenSavageHitRecently",
        "Condition:BeenHitRecently",
    ]),
    ("conditionHitByFireDamageRecently", &[
        "Condition:HitByFireDamageRecently",
        "Condition:BeenHitRecently",
    ]),
    ("conditionHitByColdDamageRecently", &[
        "Condition:HitByColdDamageRecently",
        "Condition:BeenHitRecently",
    ]),
    ("conditionHitByLightningDamageRecently", &[
        "Condition:HitByLightningDamageRecently",
        "Condition:BeenHitRecently",
    ]),
    ("conditionHitBySpellDamageRecently", &[
        "Condition:HitBySpellDamageRecently",
        "Condition:BeenHitRecently",
    ]),
    ("conditionTakenFireDamageFromEnemyHitRecently", &[
        "Condition:TakenFireDamageFromEnemyHitRecently",
        "Condition:BeenHitRecently",
    ]),
    ("conditionBlockedRecently", &["Condition:BlockedRecently"]),
    ("conditionActiveBlockedRecently", &["Condition:ActiveBlockedRecently"]),
    ("conditionBlockedAttackRecently", &[
        "Condition:BlockedAttackRecently",
        "Condition:BlockedRecently",
    ]),
    ("conditionBlockedSpellRecently", &[
        "Condition:BlockedSpellRecently",
        "Condition:BlockedRecently",
    ]),
    ("conditionParriedRecently", &["Condition:ParriedRecently", "Condition:BlockedRecently"]),
    ("conditionDodgeRolledRecently", &["Condition:DodgeRolledRecently"]),
    ("conditionEnergyShieldRechargeRecently", &["Condition:EnergyShieldRechargeRecently"]),
    ("conditionEnergyShieldRechargePastTwoSec", &["Condition:EnergyShieldRechargePastTwoSec"]),
    ("conditionStoppedTakingDamageOverTimeRecently", &[
        "Condition:StoppedTakingDamageOverTimeRecently",
    ]),
    ("buffBastionOfHope", &["Condition:BastionOfHopeActive"]),
    ("buffNgamahuFlamesAdvance", &["Condition:NgamahuFlamesAdvance"]),
    ("conditionUsedSkillRecently", &["Condition:UsedSkillRecently"]),
    ("conditionAttackedRecently", &["Condition:AttackedRecently", "Condition:UsedSkillRecently"]),
    ("conditionCastSpellRecently", &["Condition:CastSpellRecently", "Condition:UsedSkillRecently"]),
    ("conditionStunnedWhileCastingRecently", &["Condition:StunnedWhileCastingRecently"]),
    ("conditionCastLast1Seconds", &["Condition:CastLast1Seconds"]),
    ("conditionSuppressedRecently", &["Condition:SuppressedRecently"]),
    ("conditionUsedFireSkillRecently", &[
        "Condition:UsedFireSkillRecently",
        "Condition:UsedSkillRecently",
    ]),
    ("conditionUsedColdSkillRecently", &[
        "Condition:UsedColdSkillRecently",
        "Condition:UsedSkillRecently",
    ]),
    ("conditionUsedMinionSkillRecently", &[
        "Condition:UsedMinionSkillRecently",
        "Condition:UsedSkillRecently",
    ]),
    ("conditionUsedTravelSkillRecently", &[
        "Condition:UsedTravelSkillRecently",
        "Condition:UsedMovementSkillRecently",
        "Condition:UsedSkillRecently",
    ]),
    ("conditionUsedDashRecently", &[
        "Condition:CastDashRecently",
        "Condition:UsedTravelSkillRecently",
        "Condition:UsedMovementSkillRecently",
        "Condition:UsedSkillRecently",
    ]),
    ("conditionUsedMovementSkillRecently", &[
        "Condition:UsedMovementSkillRecently",
        "Condition:UsedSkillRecently",
    ]),
    ("conditionUsedVaalSkillRecently", &[
        "Condition:UsedVaalSkillRecently",
        "Condition:UsedSkillRecently",
    ]),
    ("conditionUsedSkillFromReadyStanceRecently", &[
        "Condition:UsedSkillFromReadyStanceRecently",
        "Condition:UsedSkillRecently",
    ]),
    ("conditionSoulGainPrevention", &["Condition:SoulGainPrevention"]),
    ("conditionUsedWarcryRecently", &[
        "Condition:UsedWarcryRecently",
        "Condition:UsedWarcryInPast8Seconds",
        "Condition:UsedSkillRecently",
    ]),
    ("conditionUsedWarcryInPast8Seconds", &["Condition:UsedWarcryInPast8Seconds"]),
    ("DetonatedMinesRecently", &["Condition:DetonatedMinesRecently"]),
    ("TriggeredTrapsRecently", &["Condition:TriggeredTrapsRecently"]),
    ("conditionThrownTrapOrMineRecently", &["Condition:TrapOrMineThrownRecently"]),
    ("conditionCastMarkRecently", &["Condition:CastMarkRecently"]),
    ("conditionSpawnedCorpseRecently", &["Condition:SpawnedCorpseRecently"]),
    ("conditionConsumedCorpseRecently", &["Condition:ConsumedCorpseRecently"]),
    ("conditionConsumedCorpseInPast2Sec", &["Condition:ConsumedCorpseInPast2Sec"]),
    ("conditionRavenousCorpseConsumed", &["Condition:RavenousCorpseConsumed"]),
    ("conditionTauntedEnemyRecently", &["Condition:TauntedEnemyRecently"]),
    ("conditionLostEnduranceChargeInPast8Sec", &["Condition:LostEnduranceChargeInPast8Sec"]),
    ("conditionBlockedHitFromUniqueEnemyInPast10Sec", &[
        "Condition:BlockedHitFromUniqueEnemyInPast10Sec",
    ]),
    ("conditionKilledUniqueEnemy", &["Condition:KilledUniqueEnemy"]),
    ("conditionImpaledRecently", &["Condition:ImpaledRecently"]),
    ("conditionHaveManaStorm", &["Condition:SacrificeManaForLightning"]),
    ("conditionHitsAlwaysStun", &["Condition:AlwaysStunning"]),
    ("conditionHitsAlwaysHeavyStun", &["Condition:AlwaysHeavyStunning"]),
    ("conditionEnemyHasOpenWeakness", &["Condition:EnemyHasOpenWeakness"]),
    ("conditionOpenWeaknessEnemyPresence", &["Condition:OpenWeaknessEnemyPresence"]),
];

#[rustfmt::skip]
static FLAGS: &[Row] = &[
    ("conditionLowRunicWard", &["Condition:LowRunicWard", "Condition:MissingRunicWard"]),
    ("conditionMissingRunicWard", &["Condition:MissingRunicWard"]),
    ("conditionNoRunicWard", &[
        "Condition:NoRunicWard",
        "Condition:LowRunicWard",
        "Condition:MissingRunicWard",
    ]),
    ("minionsConditionCreatedRecently", &["Condition:MinionsCreatedRecently"]),
    ("EVBypass", &["Condition:EVBypass"]),
    ("arcaneCloakUsedRecentlyCheck", &["Condition:ArcaneCloakUsedRecently"]),
    ("eldritchEmpowermentSacrifice", &["Condition:EldritchEmpowermentSacrifice"]),
    ("aspectOfTheAvianAviansMight", &["Condition:AviansMightActive"]),
    ("aspectOfTheAvianAviansFlight", &["Condition:AviansFlightActive"]),
    ("aspectOfTheCatCatsStealth", &["Condition:CatsStealthActive"]),
    ("aspectOfTheCatCatsAgility", &["Condition:CatsAgilityActive"]),
    ("Unbound", &["Condition:Unbound"]),
    ("bloodSacramentReservationEHP", &["Condition:BloodSacramentReservationEHP"]),
    ("BrandsInLastQuarter", &["Condition:BrandLastQuarter", "Condition:BrandLastHalf"]),
    ("BrandsInLastHalf", &["Condition:BrandLastHalf"]),
    ("carrionGolemEqualsChaosGolem", &["Condition:CarrionEqualChaosGolem"]),
    ("chaosGolemEqualsStoneGolem", &["Condition:ChaosEqualStoneGolem"]),
    ("stoneGolemEqualsCarrionGolem", &["Condition:StoneEqualCarrionGolem"]),
    ("clashCondition", &["Condition:EnemyHigherLifePercent"]),
    ("channellingCycloneCheck", &["Condition:ChannellingCyclone"]),
    ("embraceMadnessActive", &["Condition:AffectedByGloriousMadness"]),
    ("eyeOfWinterCold", &["Condition:EyeOfWinterCold"]),
    ("eyeOfWinterFire", &["Condition:EyeOfWinterFire"]),
    ("eyeOfWinterLightning", &["Condition:EyeOfWinterLightning"]),
    ("flameWallAddedDamage", &["Condition:FlameWallAddedDamage"]),
    ("freshMeatBuffs", &["Condition:FreshMeatActive"]),
    ("greaterHarbingerOfTimeSlipstream", &["Condition:GreaterHarbingerOfTime"]),
    ("harbingerOfTimeSlipstream", &["Condition:HarbingerOfTime"]),
    ("infusedChannellingInfusion", &["Condition:InfusionActive"]),
    ("onLeyline", &["Condition:OnLeyline"]),
    ("meatShieldEnemyNearYou", &["Condition:MeatShieldEnemyNearYou"]),
    ("momentumDamage", &["Condition:Moved2m"]),
    ("parryActive", &["Condition:ParryActive"]),
    ("physicalAegisDepleted", &["Condition:PhysicalAegisDepleted"]),
    ("deathmarkDeathmarkActive", &["Condition:EnemyHasDeathmark"]),
    ("animateWeaponLingeringBlade", &["Condition:AnimatingLingeringBlades"]),
    ("conditionOldSpear", &["Condition:SpearOlderThanHalfSecond"]),
    ("changedStance", &["Condition:ChangedStanceRecently"]),
    ("summonHolyRelicEnableHolyRelicBoon", &["Condition:HolyRelicBoonActive"]),
    ("twisterCold", &["Condition:TwisterCold"]),
    ("twisterFire", &["Condition:TwisterFire"]),
    ("twisterLightning", &["Condition:TwisterLightning"]),
    ("conditionInsane", &["Condition:Insane"]),
    ("conditionShapeshifted", &["Condition:Shapeshifted"]),
    ("conditionLinkedRecently", &["Condition:LinkedRecently"]),
    ("enemyInRFOrScorchingRay", &["Condition:InRFOrScorchingRay"]),
];

#[rustfmt::skip]
static ENEMY_FLAGS: &[Row] = &[
    ("conditionEnemyExitedPresenceRecently", &["Condition:ExitedPresenceRecently"]),
    ("conditionEnemyExitedPresenceRecently#2", &["Condition:EnteredPresenceRecently"]),
    ("conditionEnemyMoving", &["Condition:Moving"]),
    ("conditionBleedAggravated", &["Condition:BleedAggravated"]),
    ("conditionEnemyFullLife", &["Condition:FullLife"]),
    ("conditionEnemyLowLife", &["Condition:LowLife"]),
    ("conditionEnemyCursed", &["Condition:Cursed"]),
    ("conditionEnemyDazed", &["Condition:Dazed"]),
    ("conditionEnemyStunned", &["Condition:Stunned"]),
    ("conditionEnemyHeavyStunned", &[
        "Condition:HeavyStunned",
        "Condition:Stunned",
        "Condition:Immobilised",
    ]),
    ("conditionEnemyBleeding", &["Condition:Bleeding"]),
    ("conditionEnemyPoisoned", &["Condition:Poisoned"]),
    ("conditionEnemyMaimed", &["Condition:Maimed"]),
    ("conditionEnemyHindered", &["Condition:Hindered"]),
    ("conditionEnemyBlinded", &["Condition:Blinded"]),
    ("conditionEnemyPinned", &[
        "Condition:Pinned",
        "Condition:Immobilised",
        "CannotEvade",
        "Condition:StunnedRecently",
    ]),
    ("conditionEnemyTaunted", &["Condition:Taunted"]),
    ("conditionEnemyDebilitated", &["Condition:Debilitated"]),
    ("conditionEnemyImmobilised", &["Condition:Immobilised"]),
    ("conditionEnemyPacified", &["Condition:Pacified"]),
    ("conditionEnemyAffectedByHazardRecently", &["Condition:AffectedByHazardRecently"]),
    ("conditionEnemyBurning", &["Condition:Burning"]),
    ("conditionEnemyIgnited", &["Condition:Ignited"]),
    ("conditionEnemyScorched", &["Condition:Scorched", "Condition:ScorchedConfig"]),
    ("conditionEnemyOnScorchedGround", &["Condition:Scorched", "Condition:OnScorchedGround"]),
    ("conditionEnemyChilled", &["Condition:Chilled", "Condition:ChilledConfig"]),
    ("conditionEnemyChilledByYourHits", &["Condition:Chilled", "Condition:ChilledByYourHits"]),
    ("conditionEnemyOnChilledGround", &["Condition:OnChilledGround", "Condition:Chilled"]),
    ("conditionEnemyBrittle", &["Condition:Brittle", "Condition:BrittleConfig"]),
    ("conditionEnemyOnBrittleGround", &["Condition:Brittle", "Condition:OnBrittleGround"]),
    ("conditionEnemyShocked", &["Condition:Shocked", "Condition:ShockedConfig"]),
    ("conditionEnemyElectrocuted", &["Condition:Electrocuted", "Condition:Immobilised"]),
    ("conditionEnemyOnShockedGround", &["Condition:Shocked", "Condition:OnShockedGround"]),
    ("conditionEnemySapped", &["Condition:Sapped", "Condition:SappedConfig"]),
    ("conditionEnemyOnSappedGround", &["Condition:Sapped", "Condition:OnSappedGround"]),
    ("conditionEnemyIsolated", &["Condition:Isolated"]),
    ("conditionEnemyIntimidated", &["Condition:Intimidated"]),
    ("conditionEnemyCrushed", &["Condition:Crushed"]),
    ("conditionNearLinkedTarget", &["Condition:NearLinkedTarget"]),
    ("conditionEnemyUnnerved", &["Condition:Unnerved"]),
    ("conditionEnemyCriticalWeakness", &["Condition:ApplyCriticalWeakness"]),
    ("conditionEnemyOnConsecratedGround", &["Condition:OnConsecratedGround"]),
    ("conditionEnemyHaveEnergyShield", &["Condition:HaveEnergyShield"]),
    ("conditionEnemyOnFungalGround", &["Condition:OnFungalGround"]),
    ("conditionEnemyInChillingArea", &["Condition:InChillingArea"]),
    ("conditionEnemyInFrostGlobe", &["Condition:EnemyInFrostGlobe"]),
    ("conditionBetweenYouAndLinkedTarget", &["Condition:BetweenYouAndLinkedTarget"]),
    ("conditionEnemyRareOrUnique", &["Condition:RareOrUnique"]),
];

#[rustfmt::skip]
static BASES: &[Row] = &[
    ("unwillingOfferingPower", &["Multiplier:UnwillingOfferingPower"]),
    ("nearbyBleedingEnemies", &["Multiplier:NearbyBleedingEnemies"]),
    ("ActiveBrands", &["Multiplier:ConfigActiveBrands"]),
    ("BrandsAttachedToEnemy", &["Multiplier:ConfigBrandsAttachedToEnemy"]),
    ("carrionGolemNearbyMinion", &["Multiplier:NearbyNonGolemMinion"]),
    ("frostShieldStages", &["Multiplier:FrostShieldStage"]),
    ("multiplierHexDoom", &["Multiplier:HexDoomStack"]),
    ("heraldOfAgonyVirulenceStack", &["Multiplier:VirulenceStack"]),
    ("incisionConsumedRecently", &["Multiplier:IncisionConsumedRecently"]),
    ("intensifyIntensity", &["Multiplier:Intensity"]),
    ("multiplierLinkedTargets", &["Multiplier:LinkedTargets"]),
    ("linkedSourceRate", &["IntuitiveLinkSourceRate"]),
    ("sacrificedRageCount", &["Multiplier:RageSacrificedStacks"]),
    ("raiseSpectreKaomFireBeamTotemStage", &["Multiplier:KaomFireBeamTotemStage"]),
    ("scavengedPlatingStacks", &["Multiplier:ScavengedPlatingStacks"]),
    ("steelWards", &["Multiplier:SteelWardCount"]),
    ("voltaxicBurstSpellsQueued", &["Multiplier:WhirlwindStages"]),
    ("multiplierCharmChargesUsedPerSecond", &["Multiplier:CharmChargesUsedPerSecond"]),
    ("windDancerStacks", &["Multiplier:WindDancerStacks"]),
    ("TotalTotemLife", &["TotalTotemLife"]),
    ("TotalRadianceSentinelLife", &["TotalRadianceSentinelLife"]),
    ("TotalVaalRejuvenationTotemLife", &["TotalVaalRejuvenationTotemLife"]),
    ("configBossFaceBroken", &["Multiplier:BossFaceBroken"]),
    ("reservedNightguard", &["ReservedNightguard"]),
];

#[rustfmt::skip]
static COMBAT_BASES: &[Row] = &[
    ("traumaStacks", &["Multiplier:TraumaStacks"]),
    ("multiplierRampage", &["Multiplier:Rampage"]),
    ("multiplierSoulEater", &["Multiplier:SoulEaterStack"]),
    ("multiplierTailwind", &["Multiplier:Tailwind"]),
    ("multiplierNearbyAlly", &["Multiplier:NearbyAlly"]),
    ("multiplierBuriedBladesInPresence", &["Multiplier:BuriedBladesInPresence"]),
    ("multiplierNearbyCorpse", &["Multiplier:NearbyCorpse"]),
    ("multiplierShockedEnemyKilledRecently", &["Multiplier:ShockedEnemyKilledRecently"]),
    ("multiplierShockedNonShockedEnemyRecently", &["Multiplier:ShockedNonShockedEnemyRecently"]),
    ("multiplierIgniteAppliedRecently", &["Multiplier:IgniteAppliedRecently"]),
    ("multiplierPoisonAppliedRecently", &["Multiplier:PoisonAppliedRecently"]),
    ("multiplierLifeSpentRecently", &["Multiplier:LifeSpentRecently"]),
    ("multiplierLifeSpentPast8s", &["Multiplier:LifeSpentPast8s"]),
    ("multiplierManaSpentRecently", &["Multiplier:ManaSpentRecently"]),
    ("multiplierNonInstantSpellCastRecently", &["Multiplier:NonInstantSpellCastRecently"]),
    ("multiplierAppliedAilmentsRecently", &["Multiplier:AppliedAilmentsRecently"]),
    ("multiplierCastLast8Seconds", &["Multiplier:CastLast8Seconds"]),
    ("multiplierAffectedByWarcryBuffDuration", &["Multiplier:AffectedByWarcryBuffDuration"]),
    ("multiplierMineDetonatedRecently", &["Multiplier:MineDetonatedRecently"]),
    ("multiplierTrapTriggeredRecently", &["Multiplier:TrapTriggeredRecently"]),
    ("multiplierBlockedPast10Sec", &["Multiplier:BlockedPast10Sec"]),
    ("multiplierPvpTvalueOverride", &["MultiplierPvpTvalueOverride"]),
];

#[rustfmt::skip]
static COMBAT_OVERRIDES: &[Row] = &[
    ("overrideCrabBarriers", &["CrabBarriers"]),
    ("overrideSiphoningCharges", &["SiphoningCharges"]),
    ("overrideChallengerCharges", &["ChallengerCharges"]),
    ("overrideBlitzCharges", &["BlitzCharges"]),
    ("overrideInspirationCharges", &["InspirationCharges"]),
    ("overrideGhostShrouds", &["GhostShrouds"]),
    ("overrideBloodCharges", &["BloodCharges"]),
    ("overrideSpiritCharges", &["SpiritCharges"]),
    ("multiplierSummonedMinion", &["Multiplier:SummonedMinion"]),
    ("multiplierMinionsInPresence", &["Multiplier:MinionPresenceCount"]),
    ("minesPerThrow", &["MineThrowCount"]),
    ("trapsPerThrow", &["TrapThrowCount"]),
];

#[rustfmt::skip]
static EFFECTIVE_FLAGS: &[Row] = &[
    ("conditionAilmentConsumed", &["Condition:AilmentConsumed"]),
    ("conditionIgniteConsumed", &["Condition:IgniteConsumed"]),
    ("conditionFreezeConsumed", &["Condition:FreezeConsumed"]),
    ("conditionShockConsumed", &["Condition:ShockConsumed"]),
    ("conditionTriggeredSkillRecently", &["Condition:TriggeredSkillRecently"]),
    ("conditionCursedEnemyRecently", &["Condition:CursedEnemyRecently"]),
    ("conditionReloadedRecently", &["Condition:ReloadedRecently"]),
    ("conditionAtCloseRange", &["Condition:AtCloseRange"]),
];

#[rustfmt::skip]
static ENEMY_BASES: &[Row] = &[
    ("enemyMultiplierEnemyPresenceSeconds", &["Multiplier:EnemyPresenceSeconds"]),
    ("multiplierRuptureStacks", &["Multiplier:RuptureStack"]),
    ("multiplierPoisonOnEnemy", &["Multiplier:PoisonStacks"]),
    ("multiplierCurseExpiredOnEnemy", &["Multiplier:CurseExpired"]),
    ("multiplierCurseDurationExpiredOnEnemy", &["Multiplier:CurseDurationExpired"]),
    ("multiplierIgniteOnEnemy", &["Multiplier:IgniteStacks"]),
];

#[rustfmt::skip]
static EFFECTIVE_BASES: &[Row] = &[
    ("multiplierPoisonOnSelf", &["Multiplier:PoisonStacks"]),
    ("skillForkCount", &["ForkedCount"]),
    ("skillChainCount", &["ChainCount"]),
    ("multiplierFreezeShockIgniteOnEnemy", &["Multiplier:FreezeShockIgniteOnEnemy"]),
    ("multiplierEnemyAffectedByGraspingVines", &["Multiplier:GraspingVinesAffectingEnemy"]),
];

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use tc_data::ConfigEntry;

    use super::super::options::RULES;
    use super::*;
    use crate::test_data::DATA;

    #[test]
    fn shaped_options_are_applying_options_with_no_other_rule() {
        let keys: BTreeSet<&str> = DATA
            .config_options()
            .iter()
            .filter_map(|entry| match entry {
                ConfigEntry::Option(option) => option.apply.as_ref(),
                ConfigEntry::Section(_) | ConfigEntry::Label(_) => None,
            })
            .filter_map(|apply| {
                apply
                    .key
                    .strip_prefix("configOption:")?
                    .strip_suffix("/apply")
            })
            .collect();
        let mut seen = BTreeSet::new();
        for &(_, rows) in SHAPED {
            for &(var, names) in rows {
                assert!(keys.contains(var), "{var}");
                assert!(!names.is_empty(), "{var}");
                assert!(seen.insert(var), "{var}");
                assert!(RULES.iter().all(|rule| rule.var != var), "{var}");
            }
        }
    }
}
