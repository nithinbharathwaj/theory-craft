//! The chances of the non-damaging ailments, the buildups and exposure in one pass,
//! `offence.nondamaging_chances`.

// Behaviour reference: Modules/CalcOffence.lua calcs.offence § chill chance (lines 5903-5914),
// freeze chance (lines 5916-5919), poise-related debuffs (lines 5921-5963), scaling threshold
// ailment chance (lines 5966-6002), elemental exposure (lines 6004-6009), user damage type config
// (lines 6011-6017) @ 868135ae

use tc_core::calc::ailment::non_damaging::{Buildup, BuildupRate, NonDamagingAilment};
use tc_core::calc::ailment::{ChanceMods, InflictChance};
use tc_core::calc::damage::{DamageType, DamageTypeMap};
use tc_core::calc::pob_math::lua;
use tc_core::model::{ModKind, ModName};
use tc_core::stats::OutStat;
use tc_data::GameData;

use super::{OUTPUTS, names, not_a_number, source, type_stats};
use crate::calc_env::whole_u32;
use crate::stages::offence::ailments::AilmentMode;
use crate::stages::offence::ailments::source::AilmentSource;
use crate::stages::offence::mods::Mods;
use crate::stages::offence::speed::enemy_of;
use crate::stages::setup::tables::Tables;
use crate::{
    CalcError, CfgSel, HandStat, InvocationId, OffenceAt, OutFamily, Stage, StageCtx, StageId,
};

const ID: StageId = StageId::new("offence.nondamaging_chances");

/// PoB's `data.buildupTypes`.
const BUILDUP_TYPES: &str = "buildupTypes";

/// PoB's `data.defaultAilmentDamageTypes`.
const DEFAULT_TYPES: &str = "defaultAilmentDamageTypes";

/// PoB's `data.monsterPoiseThresholdTable`.
const POISE_THRESHOLDS: &str = "monsterPoiseThresholdTable";

/// The names and stats of one buildup.
#[derive(Debug)]
struct BuildupNames {
    source: AilmentSource,
    scale: f64,
    threshold: Vec<ModName>,
    instead: [ModName; 1],
    buildup: [ModName; 2],
    increased_instead: [ModName; 1],
    enemy_more: Vec<ModName>,
    cannot: [ModName; 1],
    stats: DamageTypeMap<Option<[HandStat; 2]>>,
    average: OutStat,
}

impl BuildupNames {
    fn new(tables: Tables<'_>, buildup: Buildup) -> Result<Self, CalcError> {
        let name = buildup.name();
        let stun = buildup == Buildup::HeavyStun;
        let ailment = matches!(buildup, Buildup::Freeze | Buildup::Electrocute);
        let optional = |on: bool, pob: &str| on.then(|| ModName::from_pob(pob));
        let threshold = [
            Some(ModName::from_pob("PoiseThreshold")),
            Some(ModName::from_pob(&format!("{name}Threshold"))),
            optional(stun, "EnemyStunThreshold"),
            optional(ailment, "EnemyAilmentThreshold"),
        ];
        let enemy_more = [
            Some(ModName::from_pob(&format!("{name}Buildup"))),
            Some(ModName::from_pob("ImmobilisationBuildup")),
            optional(stun, "StunBuildup"),
        ];
        Ok(Self {
            source: source(tables, BUILDUP_TYPES, name)?,
            scale: tables.constant("gameConstants", damage_scale(buildup))?,
            threshold: threshold.into_iter().flatten().collect(),
            instead: names([&format!("PinBuildupInsteadOf{name}Buildup")]),
            buildup: names([&format!("Enemy{name}Buildup"), "EnemyImmobilisationBuildup"]),
            increased_instead: names(["EnemyImmobilisationBuildup"]),
            enemy_more: enemy_more.into_iter().flatten().collect(),
            cannot: names([&format!("Cannot{name}")]),
            stats: type_stats(name)?,
            average: OutStat::from_pob(&format!("{name}BuildupAvg")).ok_or(
                CalcError::MissingData {
                    table: OUTPUTS,
                    key: name,
                },
            )?,
        })
    }
}

/// The game constant scaling `buildup`'s damage.
const fn damage_scale(buildup: Buildup) -> &'static str {
    match buildup {
        Buildup::Freeze => "FreezeDamageScale",
        Buildup::Electrocute => "ElectrocuteDamageScale",
        Buildup::HeavyStun => "HeavyStunDamageScale",
        Buildup::Pin => "PinDamageScale",
    }
}

/// The names and stats of shock's chance, which scales with mitigated damage against the
/// enemy's threshold.
#[derive(Debug)]
struct ShockNames {
    source: AilmentSource,
    multiplier: f64,
    chance: [ModName; 2],
    enemy: [ModName; 1],
    cannot: [ModName; 1],
    never_crit: [ModName; 1],
    stats: DamageTypeMap<Option<[HandStat; 2]>>,
}

/// The names of one element's exposure.
#[derive(Debug)]
struct ExposureNames {
    chance: [ModName; 1],
    flag: Box<str>,
}

/// The non-damaging chance stage of one calculation.
#[derive(Debug)]
pub struct NonDamagingChances {
    mode: AilmentMode,
    chill: AilmentSource,
    chill_multiplier: f64,
    poise: Option<f64>,
    buildups: Vec<BuildupNames>,
    shock: ShockNames,
    exposure: [ExposureNames; 3],
    inflict_exposure: [ModName; 1],
}

impl NonDamagingChances {
    /// The stage in `mode` against an enemy of `enemy_level`, reading the game constants and
    /// ailment tables of `data`.
    ///
    /// # Errors
    ///
    /// [`CalcError::MissingData`] when the data lacks a game constant or an entry of the
    /// ailment tables the stage reads.
    pub fn new(data: &GameData, mode: AilmentMode, enemy_level: f64) -> Result<Self, CalcError> {
        let tables = Tables::new(data);
        let game = |key| tables.constant("gameConstants", key);
        let exposure = |element: &str| ExposureNames {
            chance: names([&format!("{element}ExposureChance")]),
            flag: format!("apply{element}Exposure").into(),
        };
        Ok(Self {
            mode,
            chill: source(tables, DEFAULT_TYPES, "Chill")?,
            chill_multiplier: game("ChillEffectMultiplier")?,
            poise: whole_u32(enemy_level)
                .and_then(|level| tables.entry(POISE_THRESHOLDS, level).ok()),
            buildups: Buildup::ALL
                .into_iter()
                .map(|buildup| BuildupNames::new(tables, buildup))
                .collect::<Result<_, _>>()?,
            shock: ShockNames {
                source: source(tables, DEFAULT_TYPES, "Shock")?.after_mitigation(),
                multiplier: game("ShockChanceMultiplier")?,
                chance: names(["EnemyShockChance", "AilmentChance"]),
                enemy: names(["SelfShockChance"]),
                cannot: names(["CannotShock"]),
                never_crit: names(["NeverCrit"]),
                stats: type_stats("Shock")?,
            },
            exposure: [
                exposure(DamageType::Fire.name()),
                exposure(DamageType::Cold.name()),
                exposure(DamageType::Lightning.name()),
            ],
            inflict_exposure: names(["InflictExposure"]),
        })
    }
}

impl Stage for NonDamagingChances {
    fn id(&self) -> StageId {
        ID
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[
            OutFamily::Offence,
            OutFamily::HandOffence,
            OutFamily::OffenceAilments,
        ]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let at = OffenceAt::of(invocation)?;
        let threshold = ctx
            .state()
            .stats(at.actor)?
            .get(OutStat::EnemyAilmentThreshold)
            .ok_or(not_a_number(ID, "EnemyAilmentThreshold"))?;
        self.chill(ctx, &at, threshold)?;
        ctx.set_pass_stat(&at, HandStat::FreezeChanceOnHit, 0.0)?;
        ctx.set_pass_stat(&at, HandStat::FreezeChanceOnCrit, 0.0)?;
        ctx.set_skill_flag(&at.skill, "inflictFreeze", false)?;
        ctx.set_skill_flag(&at.skill, "inflictElectrocute", false)?;
        for buildup in &self.buildups {
            self.buildup(ctx, &at, buildup)?;
        }
        self.shock(ctx, &at, threshold)?;
        self.exposure(ctx, &at)?;
        if self.mode == AilmentMode::Crit {
            for ailment in NonDamagingAilment::ALL {
                ctx.set_pass_stat(&at, on_hit(ailment), 0.0)?;
            }
        }
        Ok(())
    }
}

impl NonDamagingChances {
    /// Chill's chances: certain when the average cold hit is above the enemy's threshold over
    /// chill's effect multiplier, else none.
    fn chill(
        &self,
        ctx: &mut StageCtx<'_>,
        at: &OffenceAt,
        threshold: f64,
    ) -> Result<(), CalcError> {
        let damage = self.chill.average(ctx, at)?.hit;
        let minimum = threshold / self.chill_multiplier;
        ctx.set_pass_stat(at, HandStat::ChillMinimumThreshold, minimum)?;
        let chills = damage > minimum;
        let chance = if chills { 100.0 } else { 0.0 };
        ctx.set_pass_stat(at, HandStat::ChillChanceOnHit, chance)?;
        ctx.set_pass_stat(at, HandStat::ChillChanceOnCrit, chance)?;
        ctx.set_skill_flag(&at.skill, "inflictChill", chills)
    }

    /// One buildup's average per hit, in percent of the enemy's poise; 0 for a skill that does
    /// not hit, a fake hit or a skill that cannot inflict it.
    fn buildup(
        &self,
        ctx: &mut StageCtx<'_>,
        at: &OffenceAt,
        names: &BuildupNames,
    ) -> Result<(), CalcError> {
        let mods = Mods::skill(ctx, &at.skill)?;
        let enemy = Mods::actor(ctx, enemy_of(ctx, at.actor)?)?;
        let poise = self.poise.ok_or(CalcError::MissingData {
            table: POISE_THRESHOLDS,
            key: "[enemyLevel]",
        })?;
        let threshold = lua::floor(poise * enemy.modifier(ctx, CfgSel::Nil, &names.threshold)?);
        let damage = names.source.poise(ctx, at, |kind| names.stats[kind])?;
        let cfg = at.cfg();
        let increased = if mods.flag(ctx, cfg, &names.instead)? {
            &names.increased_instead[..]
        } else {
            &names.buildup[..]
        };
        let rate = BuildupRate {
            scale: names.scale,
            threshold,
            increased: mods.sum(ctx, ModKind::Inc, cfg, increased)?,
            more: mods.more(ctx, cfg, &names.buildup)?
                * enemy.modifier(ctx, CfgSel::Nil, &names.enemy_more)?,
        };
        let flags = &ctx.skill_calc(&at.skill)?.flags;
        let hits = flags.contains("hit") && !flags.contains("fakeHit");
        let average = if hits && !mods.flag(ctx, cfg, &names.cannot)? {
            damage * rate.per_damage()
        } else {
            0.0
        };
        ctx.set_stat(at.actor, names.average, average)
    }

    /// Shock's chances: the mitigated lightning hit against the enemy's threshold.
    fn shock(
        &self,
        ctx: &mut StageCtx<'_>,
        at: &OffenceAt,
        threshold: f64,
    ) -> Result<(), CalcError> {
        let mods = Mods::skill(ctx, &at.skill)?;
        let enemy = Mods::actor(ctx, enemy_of(ctx, at.actor)?)?;
        let names = &self.shock;
        let damage = names
            .source
            .range(ctx, at, |kind| names.stats[kind])?
            .halfway();
        let cfg = at.cfg();
        let chance_mods = ChanceMods {
            base: mods.sum(ctx, ModKind::Base, cfg, &names.chance)?
                + enemy.sum(ctx, ModKind::Base, CfgSel::Nil, &names.enemy)?,
            increased: mods.sum(ctx, ModKind::Inc, cfg, &names.chance)?
                + enemy.sum(ctx, ModKind::Inc, CfgSel::Nil, &names.enemy)?,
            more: mods.more(ctx, cfg, &names.chance)?
                * enemy.more(ctx, CfgSel::Nil, &names.enemy)?,
        };
        let scaled = |damage| chance_mods.threshold_chance(damage, threshold, names.multiplier);
        let flags = &ctx.skill_calc(&at.skill)?.flags;
        let hits = flags.contains("hit") && !flags.contains("fakeHit");
        let chance = if hits && !mods.flag(ctx, cfg, &names.cannot)? {
            InflictChance {
                on_hit: scaled(damage.hit),
                on_crit: scaled(damage.crit),
            }
            .capped()
        } else {
            InflictChance::default()
        };
        ctx.set_pass_stat(at, HandStat::ShockChanceOnHit, chance.on_hit)?;
        ctx.set_pass_stat(at, HandStat::ShockChanceOnCrit, chance.on_crit)?;
        let on_crit = if mods.flag(ctx, cfg, &names.never_crit)? {
            0.0
        } else {
            chance.on_crit
        };
        if chance.on_hit + on_crit > 0.0 {
            ctx.set_skill_flag(&at.skill, "inflictShock", true)?;
        }
        Ok(())
    }

    /// The skill flag of each element whose exposure the skill applies.
    fn exposure(&self, ctx: &mut StageCtx<'_>, at: &OffenceAt) -> Result<(), CalcError> {
        let mods = Mods::skill(ctx, &at.skill)?;
        for names in &self.exposure {
            let chance = mods.sum(ctx, ModKind::Base, at.cfg(), &names.chance)?;
            if chance > 0.0 || mods.flag(ctx, at.cfg(), &self.inflict_exposure)? {
                ctx.set_skill_flag(&at.skill, &names.flag, true)?;
            }
        }
        Ok(())
    }
}

/// The non-crit chance stat of `ailment`.
const fn on_hit(ailment: NonDamagingAilment) -> HandStat {
    match ailment {
        NonDamagingAilment::Chill => HandStat::ChillChanceOnHit,
        NonDamagingAilment::Freeze => HandStat::FreezeChanceOnHit,
        NonDamagingAilment::Shock => HandStat::ShockChanceOnHit,
    }
}
