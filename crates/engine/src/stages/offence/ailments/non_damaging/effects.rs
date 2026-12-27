//! What the non-damaging ailments, knockback and stun do in one pass,
//! `offence.nondamaging_ailments`.

// Behaviour reference: Modules/CalcOffence.lua calcs.offence § non-damaging ailments effect and
// duration modifiers (lines 6033-6168), knockback chance and distance (lines 6170-6179), enemy
// stun modifiers (lines 6181-6217) @ 868135ae

use tc_core::calc::ailment::InflictChance;
use tc_core::calc::ailment::non_damaging::{
    StunDuration, ailment_duration, chill_source_effect, stun_threshold_mod,
};
use tc_core::calc::pob_math::helpers::round;
use tc_core::calc::pob_math::lua;
use tc_core::model::{ModKind, ModName, SkillTypeId};
use tc_data::GameData;

use super::{AILMENT_DATA, DebuffExpiry, names, required, source};
use crate::stages::offence::BuffMode;
use crate::stages::offence::ailments::source::AilmentSource;
use crate::stages::offence::mods::{Mods, lua_number};
use crate::stages::offence::speed::enemy_of;
use crate::stages::setup::tables::Tables;
use crate::{
    CalcError, CfgSel, HandStat, InvocationId, OffenceAt, OutFamily, Stage, StageCtx, StageId,
};

const ID: StageId = StageId::new("offence.nondamaging_ailments");

/// PoB's `data.defaultAilmentDamageTypes`.
const DEFAULT_TYPES: &str = "defaultAilmentDamageTypes";

/// The base duration of a stun when the skill sets none, in seconds.
const BASE_STUN_DURATION: f64 = 0.35;

/// The names, data and stats of chill or shock's effect.
#[derive(Debug)]
struct EffectNames {
    source: AilmentSource,
    duration: f64,
    as_though: [ModName; 1],
    own_duration: [ModName; 3],
    enemy_duration: [ModName; 3],
    own_magnitude: [ModName; 2],
    enemy_magnitude: [ModName; 2],
    flag: &'static str,
    on_hit: HandStat,
    on_crit: HandStat,
    chance: HandStat,
    duration_stat: HandStat,
    effect: HandStat,
}

impl EffectNames {
    fn new(tables: Tables<'_>, name: &'static str, stats: EffectStats) -> Result<Self, CalcError> {
        Ok(Self {
            source: source(tables, DEFAULT_TYPES, name)?,
            duration: tables.member(AILMENT_DATA, name, "duration")?,
            as_though: names([&format!("{name}AsThoughDealing")]),
            own_duration: names([
                &format!("Enemy{name}Duration"),
                "EnemyElementalAilmentDuration",
                "EnemyAilmentDuration",
            ]),
            enemy_duration: names([
                &format!("Self{name}Duration"),
                "SelfElementalAilmentDuration",
                "SelfAilmentDuration",
            ]),
            own_magnitude: names([&format!("Enemy{name}Magnitude"), "AilmentMagnitude"]),
            enemy_magnitude: names([&format!("Self{name}Magnitude"), "AilmentMagnitude"]),
            flag: stats.flag,
            on_hit: stats.on_hit,
            on_crit: stats.on_crit,
            chance: stats.chance,
            duration_stat: stats.duration,
            effect: stats.effect,
        })
    }
}

/// The pass stats and skill flag of chill or shock.
#[derive(Clone, Copy)]
struct EffectStats {
    flag: &'static str,
    on_hit: HandStat,
    on_crit: HandStat,
    chance: HandStat,
    duration: HandStat,
    effect: HandStat,
}

const CHILL: EffectStats = EffectStats {
    flag: "chill",
    on_hit: HandStat::ChillChanceOnHit,
    on_crit: HandStat::ChillChanceOnCrit,
    chance: HandStat::ChillChance,
    duration: HandStat::ChillDuration,
    effect: HandStat::ChillEffectMod,
};

const SHOCK: EffectStats = EffectStats {
    flag: "shock",
    on_hit: HandStat::ShockChanceOnHit,
    on_crit: HandStat::ShockChanceOnCrit,
    chance: HandStat::ShockChance,
    duration: HandStat::ShockDuration,
    effect: HandStat::ShockEffectMod,
};

/// The names and data of the chill a chilling area inflicts.
#[derive(Debug)]
struct AreaNames {
    types: [&'static str; 2],
    default: f64,
    max: f64,
    max_override: [ModName; 1],
    magnitude: [ModName; 2],
    more_magnitude: [ModName; 1],
    duration: [ModName; 3],
}

/// The names of knockback and stun.
#[derive(Debug)]
struct HitNames {
    freeze_duration: [ModName; 3],
    enemy_freeze_duration: [ModName; 4],
    enemy_knockback: [ModName; 1],
    knockback_distance: [ModName; 1],
    stun_threshold: [ModName; 1],
    stun_duration: [ModName; 1],
    stun_duration_on_crit: [ModName; 1],
    double_stun: [ModName; 1],
    enemy_double_stun: [ModName; 1],
    stun_recovery: [ModName; 1],
}

/// The non-damaging effects stage of one calculation.
#[derive(Debug)]
pub struct NonDamagingEffects<'d> {
    tables: Tables<'d>,
    debuff: DebuffExpiry,
    area: AreaNames,
    effects: [EffectNames; 2],
    hit: HitNames,
}

impl<'d> NonDamagingEffects<'d> {
    /// The stage in `mode`, reading the ailment tables and constants of `data`.
    ///
    /// # Errors
    ///
    /// [`CalcError::MissingData`] when the data lacks chill's or shock's entry of an ailment
    /// table, or the debuff expiry cap.
    pub fn new(data: &'d GameData, mode: BuffMode) -> Result<Self, CalcError> {
        let tables = Tables::new(data);
        Ok(Self {
            tables,
            debuff: DebuffExpiry::new(tables, mode)?,
            area: AreaNames {
                types: ["ChillingArea", "NonHitChill"],
                default: tables.member(AILMENT_DATA, "Chill", "default")?,
                max: tables.member(AILMENT_DATA, "Chill", "max")?,
                max_override: names(["ChillMax"]),
                magnitude: names(["EnemyChillMagnitude", "AilmentMagnitude"]),
                more_magnitude: names(["EnemyChillMagnitude"]),
                duration: names([
                    "EnemyChillDuration",
                    "EnemyAilmentDuration",
                    "EnemyElementalAilmentDuration",
                ]),
            },
            effects: [
                EffectNames::new(tables, "Chill", CHILL)?,
                EffectNames::new(tables, "Shock", SHOCK)?,
            ],
            hit: HitNames {
                freeze_duration: names([
                    "EnemyFreezeDuration",
                    "EnemyAilmentDuration",
                    "EnemyElementalAilmentDuration",
                ]),
                enemy_freeze_duration: names([
                    "SelfFreezeDuration",
                    "SelfElementalAilmentDuration",
                    "SelfAilmentDuration",
                    "HoarfrostFreezeDuration",
                ]),
                enemy_knockback: names(["SelfKnockbackChance"]),
                knockback_distance: names(["EnemyKnockbackDistance"]),
                stun_threshold: names(["EnemyStunThreshold"]),
                stun_duration: names(["EnemyStunDuration"]),
                stun_duration_on_crit: names(["EnemyStunDurationOnCrit"]),
                double_stun: names(["DoubleEnemyStunDurationChance"]),
                enemy_double_stun: names(["SelfDoubleStunDurationChance"]),
                stun_recovery: names(["StunRecovery"]),
            },
        })
    }
}

impl Stage for NonDamagingEffects<'_> {
    fn id(&self) -> StageId {
        ID
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[OutFamily::Offence, OutFamily::HandOffence]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let at = OffenceAt::of(invocation)?;
        let pass = Pass {
            mods: Mods::skill(ctx, &at.skill)?,
            enemy: Mods::actor(ctx, enemy_of(ctx, at.actor)?)?,
            at,
        };
        self.chilling_area(ctx, &pass)?;
        let names = &self.hit;
        let cfg = pass.at.cfg();
        let freeze = 1.0
            + pass
                .mods
                .sum(ctx, ModKind::Inc, cfg, &names.freeze_duration)?
                / 100.0
            + pass
                .enemy
                .sum(ctx, ModKind::Inc, CfgSel::Nil, &names.enemy_freeze_duration)?
                / 100.0;
        ctx.set_pass_stat(&pass.at, HandStat::FreezeDurationMod, freeze)?;
        for names in &self.effects {
            self.effect(ctx, &pass, names)?;
        }
        self.knockback(ctx, &pass)?;
        self.stun(ctx, &pass)
    }
}

/// The stores and pass one invocation reads.
struct Pass {
    at: OffenceAt,
    mods: Mods,
    enemy: Mods,
}

impl NonDamagingEffects<'_> {
    /// The chill of a skill that chills by an area or without hitting.
    fn chilling_area(&self, ctx: &mut StageCtx<'_>, pass: &Pass) -> Result<(), CalcError> {
        let names = &self.area;
        let mut chills = false;
        for name in names.types {
            chills = chills || self.has_type(ctx, &pass.at, name)?;
        }
        if !chills {
            return Ok(());
        }
        let at = &pass.at;
        ctx.set_skill_flag(&at.skill, "chill", true)?;
        let cfg = at.cfg();
        let increased = pass.mods.sum(ctx, ModKind::Inc, cfg, &names.magnitude)?;
        let more = pass.mods.more(ctx, cfg, &names.more_magnitude)?;
        let effect = (1.0 + increased / 100.0) * more;
        ctx.set_pass_stat(at, HandStat::ChillEffectMod, effect)?;
        let duration = 1.0 + pass.mods.sum(ctx, ModKind::Inc, cfg, &names.duration)? / 100.0;
        ctx.set_pass_stat(at, HandStat::ChillDurationMod, duration)?;
        let max = match pass
            .mods
            .override_value(ctx, CfgSel::Nil, &names.max_override)?
        {
            Some(value) => lua_number(&value).ok_or(CalcError::NotANumber {
                stage: ID,
                stat: "ChillMax",
            })?,
            None => names.max,
        };
        let source = chill_source_effect(names.default, effect, max);
        ctx.set_pass_stat(at, HandStat::ChillSourceEffect, source)
    }

    /// Chill's or shock's chance per hit, and, when it is inflicted from any damage, its
    /// duration and effect modifier.
    fn effect(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
        names: &EffectNames,
    ) -> Result<(), CalcError> {
        let at = &pass.at;
        let chance = InflictChance {
            on_hit: required(ctx, at, names.on_hit)?,
            on_crit: required(ctx, at, names.on_crit)?,
        };
        let any = chance.on_hit + chance.on_crit > 0.0;
        if !any {
            return Ok(());
        }
        let source = names.source.average(ctx, at)?;
        let inflicted = chance.inflict(required(ctx, at, HandStat::CritChance)?, source);
        ctx.set_pass_stat(at, names.chance, inflicted.chance)?;
        let cfg = at.cfg();
        let damage = inflicted.base * pass.mods.more(ctx, cfg, &names.as_though)?;
        let deals = damage > 0.0;
        if !deals {
            return Ok(());
        }
        ctx.set_skill_flag(&at.skill, names.flag, true)?;
        let increased = pass.mods.sum(ctx, ModKind::Inc, cfg, &names.own_duration)?
            + pass
                .enemy
                .sum(ctx, ModKind::Inc, CfgSel::Nil, &names.enemy_duration)?;
        let more = pass.mods.more(ctx, cfg, &names.own_duration)?
            * pass.enemy.more(ctx, CfgSel::Nil, &names.enemy_duration)?;
        let debuff = self.debuff.multiplier(ctx, pass.enemy, at)?;
        let duration = ailment_duration(names.duration, increased, more, debuff);
        ctx.set_pass_stat(at, names.duration_stat, duration)?;
        let effect = pass.mods.modifier(ctx, cfg, &names.own_magnitude)?
            * pass.enemy.modifier(ctx, cfg, &names.enemy_magnitude)?;
        ctx.set_pass_stat(at, names.effect, effect)
    }

    /// Knockback's chance per hit and, when it can knock back, its distance.
    fn knockback(&self, ctx: &mut StageCtx<'_>, pass: &Pass) -> Result<(), CalcError> {
        let at = &pass.at;
        let chance = InflictChance {
            on_hit: required(ctx, at, HandStat::KnockbackChanceOnHit)?,
            on_crit: required(ctx, at, HandStat::KnockbackChanceOnCrit)?,
        };
        let crit_chance = required(ctx, at, HandStat::CritChance)?;
        let enemy = pass
            .enemy
            .sum(ctx, ModKind::Base, CfgSel::Nil, &self.hit.enemy_knockback)?;
        let chance = lua::min(100.0, chance.per_hit(crit_chance) + enemy);
        ctx.set_pass_stat(at, HandStat::KnockbackChance, chance)?;
        if chance > 0.0 {
            let distance = pass
                .mods
                .modifier(ctx, at.cfg(), &self.hit.knockback_distance)?;
            ctx.set_pass_stat(at, HandStat::KnockbackDistance, round(4.0 * distance))?;
        }
        Ok(())
    }

    /// The enemy's stun threshold modifier and the average duration of the stun a hit inflicts.
    fn stun(&self, ctx: &mut StageCtx<'_>, pass: &Pass) -> Result<(), CalcError> {
        let (at, names) = (&pass.at, &self.hit);
        let cfg = at.cfg();
        let reduction = -pass
            .mods
            .sum(ctx, ModKind::Inc, cfg, &names.stun_threshold)?;
        ctx.set_pass_stat(
            at,
            HandStat::EnemyStunThresholdMod,
            stun_threshold_mod(reduction),
        )?;
        let data = &ctx.skill_calc(&at.skill)?.data;
        let base = data
            .get("baseStunDuration")
            .and_then(lua_number)
            .unwrap_or(BASE_STUN_DURATION);
        let duration = StunDuration {
            base,
            increased: pass
                .mods
                .sum(ctx, ModKind::Inc, cfg, &names.stun_duration)?,
            increased_on_crit: pass.mods.sum(
                ctx,
                ModKind::Inc,
                cfg,
                &names.stun_duration_on_crit,
            )?,
            more: pass.mods.more(ctx, cfg, &names.stun_duration)?,
            double_chance: pass.mods.sum(ctx, ModKind::Base, cfg, &names.double_stun)?
                + pass
                    .enemy
                    .sum(ctx, ModKind::Base, cfg, &names.enemy_double_stun)?,
            recovery: pass
                .enemy
                .sum(ctx, ModKind::Inc, CfgSel::Nil, &names.stun_recovery)?,
        };
        let crit_chance = required(ctx, at, HandStat::CritChance)?;
        ctx.set_pass_stat(
            at,
            HandStat::EnemyStunDuration,
            duration.average(crit_chance),
        )
    }

    /// Whether the skill has PoB's skill type `name`.
    fn has_type(
        &self,
        ctx: &StageCtx<'_>,
        at: &OffenceAt,
        name: &'static str,
    ) -> Result<bool, CalcError> {
        let value = self.tables.constant("SkillType", name)?;
        let types = &ctx.skill_calc(&at.skill)?.cfg().skill.types;
        Ok(SkillTypeId::from_pob(value).is_some_and(|id| types.contains(&id)))
    }
}
