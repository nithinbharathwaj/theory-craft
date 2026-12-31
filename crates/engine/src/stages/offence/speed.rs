//! Hit chance, accuracy and speed per pass, then combined, `offence.hit_chance_speed` and
//! `offence.combine_speed` (M3-14; CalcOffence.lua lines 2936-3586).

// Behaviour reference: Modules/CalcOffence.lua calcs.offence § calculate how often you hit
// (lines 2936-3420); Modules/Data.lua data.misc AccuracyFalloffStart, MaxAccuracyRangePenalty
// (lines 266-268) @ 60e8e7c4

mod combine;

use tc_core::calc::hands::Wielding;
use tc_core::calc::hit_chance::{
    AccuracyFalloff, AttackHitChance, Evasion, HitChanceCap, accuracy_at_distance, accuracy_rating,
    enemy_block_chance, enemy_evasion, unblocked_hit_chance,
};
use tc_core::calc::pob_math::lua;
use tc_core::calc::scaler::Scaler;
use tc_core::calc::speed::{
    BaseTime, Crossbow, HitLimit, Trauma, channel_time, charge_capped, cooldown_capped,
    detonation_hit_time, hit_speed, hit_time, hit_time_override, tick_capped, time_of,
    trigger_time, use_rate,
};
use tc_core::model::{ActorLink, ModKind, ModName, ModValue, OutputName, SkillTypeId, VarId};
use tc_data::GameData;
use tc_moddb::QueryCfg;

pub use combine::{CombineSpeed, RepeatMode};

use super::BuffMode;
use super::mods::{Mods, lua_number};
use crate::stages::setup::new_mod::{NewMod, condition};
use crate::stages::setup::tables::{CHARACTER, Tables};
use crate::{
    ActorRef, CalcError, CfgSel, DiagnosticKind, Hand, HandStat, InvocationId, OffenceAt,
    OffenceCall, OutFamily, OutStat, SkillRef, Stage, StageCtx, StageId, StoredAccuracy,
};

const TRAUMA_SOURCE: &str = "Maximum Sustainable Trauma Stacks";
const SHOW_AVERAGE: &str = "showAverage";
const HIT_TIME_OVERRIDE: &str = "hitTimeOverride";
const DETONATION_LIMIT: &str = "offence.detonation_limit";

/// Hit chance, accuracy and speed of one pass, `offence.hit_chance_speed`.
#[derive(Debug)]
pub struct HitChanceSpeed<'d> {
    data: &'d GameData,
    tables: Tables<'d>,
    mode: BuffMode,
}

impl<'d> HitChanceSpeed<'d> {
    /// The stage reading `data` in calculation mode `mode`.
    #[must_use]
    pub fn new(data: &'d GameData, mode: BuffMode) -> Self {
        Self {
            data,
            tables: Tables::new(data),
            mode,
        }
    }
}

impl Stage for HitChanceSpeed<'_> {
    fn id(&self) -> StageId {
        StageId::new("offence.hit_chance_speed")
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[
            OutFamily::Offence,
            OutFamily::HandOffence,
            OutFamily::OffenceSpeed,
        ]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let pass = Pass::of(ctx, invocation, self.id())?;
        if let Some(hits) = pass.skill.average_burst_hits {
            pass.put(ctx, HandStat::AverageBurstHits, hits)?;
        } else if let Some(repeats) = ctx.pass_stat(&pass.at, HandStat::Repeats)?
            && repeats > 1.0
        {
            pass.put(ctx, HandStat::AverageBurstHits, repeats)?;
        }
        let accuracy = self.accuracy(ctx, &pass)?;
        let hit_chance = self.hit_chance(ctx, &pass, accuracy.vs_enemy)?;
        pass.compare_with_life(ctx, accuracy.rating)?;
        self.speed(ctx, &pass, hit_chance)?;
        pass.plague_bearer_limit(ctx)?;
        pass.hit_time(ctx)
    }
}

#[derive(Clone, Copy, Debug)]
struct Accuracy {
    rating: f64,
    vs_enemy: f64,
}

impl HitChanceSpeed<'_> {
    fn accuracy(&self, ctx: &mut StageCtx<'_>, pass: &Pass) -> Result<Accuracy, CalcError> {
        let cfg = pass.at.cfg();
        let mods = pass.mods;
        let accuracy = names(["Accuracy"]);
        let vs_enemy = names(["Accuracy", "AccuracyVsEnemy"]);
        let base = mods.sum(ctx, ModKind::Base, cfg, &accuracy)?;
        let base_vs = mods.sum(ctx, ModKind::Base, cfg, &vs_enemy)?;
        let increased = mods.sum(ctx, ModKind::Inc, cfg, &accuracy)?;
        let increased_vs = mods.sum(ctx, ModKind::Inc, cfg, &vs_enemy)?;
        let more = mods.more(ctx, cfg, &accuracy)?;
        let more_vs = mods.more(ctx, cfg, &vs_enemy)?;
        let player = Mods::actor(ctx, ActorRef::Player)?;
        let distance = names(["Multiplier:enemyDistance"]);
        let distance = player.sum(ctx, ModKind::Base, CfgSel::Nil, &distance)? / 10.0;
        let penalty_mod = mods.modifier(ctx, cfg, &names(["AccuracyPenalty"]))?;
        let max_penalty = -self
            .tables
            .constant(CHARACTER, "accuracy_rating_+%_final_at_max_distance_scaled")?;
        let falloff = AccuracyFalloff::new(max_penalty, penalty_mod).at_distance(distance);
        let rating = accuracy_rating(base, Scaler::new(increased, more));
        let mut vs_enemy = accuracy_rating(base_vs, Scaler::new(increased_vs, more_vs));
        let actor = Mods::actor(ctx, pass.at.actor)?;
        if !actor.flag(ctx, cfg, &names(["NoAccuracyDistancePenalty"]))? {
            vs_enemy = accuracy_at_distance(vs_enemy, falloff);
        }
        let accuracy = pass.share_accuracy(ctx, Accuracy { rating, vs_enemy })?;
        pass.put(ctx, HandStat::Accuracy, accuracy.rating)?;
        Ok(accuracy)
    }

    fn hit_chance(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
        vs_enemy: f64,
    ) -> Result<f64, CalcError> {
        let skill = &pass.skill;
        let accuracy_hit_chance = if !skill.attack || skill.fake_hit {
            100.0
        } else {
            self.attack_hit_chance(ctx, pass, vs_enemy)?
        };
        pass.put(ctx, HandStat::AccuracyHitChance, accuracy_hit_chance)?;
        let enemy = Mods::actor(ctx, pass.enemy)?;
        let cfg = pass.at.cfg();
        let block = enemy.sum(ctx, ModKind::Base, cfg, &names(["BlockChance"]))?;
        let reduction = names(["reduceEnemyBlock"]);
        let reduction = pass.mods.sum(ctx, ModKind::Base, cfg, &reduction)?;
        let mut block = enemy_block_chance(block, reduction);
        let cannot_block = enemy.flag(ctx, CfgSel::Nil, &names(["CannotBlockAttacks"]))?;
        if cannot_block && skill.attack || skill.fake_hit {
            block = 0.0;
        }
        pass.put(ctx, HandStat::EnemyBlockChance, block)?;
        let hit_chance = unblocked_hit_chance(accuracy_hit_chance, block);
        pass.put(ctx, HandStat::HitChance, hit_chance)?;
        if block > 0.0 && !skill.attack {
            ctx.set_flag(pass.at.actor, OutStat::EnemyHasSpellBlock, true)?;
        }
        Ok(hit_chance)
    }

    fn attack_hit_chance(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
        vs_enemy: f64,
    ) -> Result<f64, CalcError> {
        let cfg = pass.at.cfg();
        let enemy = Mods::actor(ctx, pass.enemy)?;
        let evasion = enemy.val(ctx, CfgSel::Nil, &ModName::from_pob("Evasion"))?;
        let hit_chance_mod = pass.mods.modifier(ctx, cfg, &names(["HitChance"]))?;
        let mut cannot_be_evaded =
            pass.mods.flag(ctx, cfg, &names(["CannotBeEvaded"]))? || pass.skill.cannot_be_evaded;
        if !cannot_be_evaded && self.mode.is_effective() {
            cannot_be_evaded = enemy.flag(ctx, CfgSel::Nil, &names(["CannotEvade"]))?;
        }
        let exceeds = names(["Condition:HitChanceCanExceed100"]);
        let cap = if pass.mods.flag(ctx, cfg, &exceeds)? {
            HitChanceCap::Uncapped
        } else {
            HitChanceCap::Capped
        };
        let evadable = if cannot_be_evaded {
            Evasion::CannotBeEvaded
        } else {
            Evasion::Evadable
        };
        let evasion = enemy_evasion(evasion);
        let chance = AttackHitChance::new(evasion, vs_enemy, hit_chance_mod, evadable, cap);
        if let Some(uncapped) = chance.uncapped {
            pass.put(ctx, HandStat::AccuracyHitChanceUncapped, uncapped)?;
        }
        if let Some(excess) = chance.excess() {
            let hand = match pass.at.hand {
                Some(Hand::OffHand) => "OffHandAttack",
                Some(Hand::MainHand) | None => "MainHandAttack",
            };
            let modifier = NewMod::new("Multiplier:ExcessHitChance", ModKind::Base, excess)
                .source("HitChanceCanExceed100")
                .tag(condition(hand));
            ctx.add_skill_mod(&pass.at.skill, modifier.build())?;
        }
        Ok(chance.capped)
    }

    fn speed(&self, ctx: &mut StageCtx<'_>, pass: &Pass, hit_chance: f64) -> Result<(), CalcError> {
        let skill = &pass.skill;
        let cast_time = self.cast_time(ctx, &pass.at.skill)?;
        if cast_time == Some(0.0) && skill.cast_time_override.is_none() && !skill.triggered {
            pass.put_time(ctx, 0.0, 0.0)
        } else if let Some(time) = skill.time_override {
            pass.put_time(ctx, time, 1.0 / time)
        } else if skill.fixed_cast_time {
            let time = cast_time.ok_or_else(|| pass.missing("castTime"))?;
            pass.put_time(ctx, time, 1.0 / time)
        } else if let Some(trigger) = skill.trigger_time
            && skill.triggered
        {
            let cfg = pass.at.cfg();
            let linked = names(["ActiveSkillsLinkedToTrigger"]);
            let linked = pass.mods.sum(ctx, ModKind::Base, cfg, &linked)?;
            let recovery = names(["CooldownRecovery"]);
            let recovery = pass.mods.sum(ctx, ModKind::Inc, cfg, &recovery)?;
            let time = trigger_time(trigger, recovery, linked);
            pass.put(ctx, HandStat::TriggerTime, time)?;
            pass.put_time(ctx, time, 1.0 / time)
        } else if let Some(rate) = skill.trigger_rate
            && skill.triggered
        {
            let time = 1.0 / rate;
            pass.put(ctx, HandStat::TriggerTime, time)?;
            pass.put_time(ctx, time, rate)?;
            ctx.set_skill_data(&pass.at.skill, SHOW_AVERAGE, ModValue::Bool(false))
        } else {
            let base_time = pass.base_time(ctx, cast_time)?;
            self.use_speed(ctx, pass, base_time, hit_chance)
        }
    }

    fn cast_time(&self, ctx: &StageCtx<'_>, skill: &SkillRef) -> Result<Option<f64>, CalcError> {
        let id = ctx.state().skill(skill)?.id();
        let record = self.data.skill(id.as_str()).map_err(CalcError::SkillData)?;
        Ok(record.and_then(|record| record.cast_time))
    }

    fn use_speed(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
        base_time: f64,
        hit_chance: f64,
    ) -> Result<(), CalcError> {
        let cfg = pass.at.cfg();
        let skill = &pass.skill;
        let more = pass.mods.more(ctx, cfg, &names(["Speed"]))?;
        let repeats = actor_number(ctx, pass.at.actor, "Repeats")?.unwrap_or(1.0);
        pass.put(ctx, HandStat::Repeats, repeats)?;
        if pass.mods.flag(ctx, CfgSel::Nil, &names(["HasTrauma"]))? {
            let speed = BaseSpeed {
                base_time,
                more,
                repeats,
                hit_chance,
            };
            pass.add_sustainable_trauma(ctx, speed)?;
        }
        pass.default_trauma_stacks(ctx)?;
        let increased = pass.mods.sum(ctx, ModKind::Inc, cfg, &names(["Speed"]))?;
        let mut speed = if skill.warcry {
            let cast_time = pass_number(ctx, &pass.at, "WarcryCastTime")?;
            1.0 / cast_time.ok_or_else(|| pass.missing("WarcryCastTime"))?
        } else {
            let attack_time = names(["TotalAttackTime"]);
            let attack_time = pass.mods.sum(ctx, ModKind::Base, cfg, &attack_time)?;
            let cast_time = names(["TotalCastTime"]);
            let cast_time = pass.mods.sum(ctx, ModKind::Base, cfg, &cast_time)?;
            use_rate(
                base_time,
                Scaler::new(increased, more),
                attack_time,
                cast_time,
            )
        };
        if skill.self_cast {
            speed *= pass.action_speed(ctx)?;
        }
        if let Some(multiplier) = skill.channel_time_multiplier {
            pass.put_channel_time(ctx, multiplier, speed)?;
        }
        if skill.totem {
            speed *= pass.totem_action_speed(ctx)?;
        }
        pass.put(ctx, HandStat::CastRate, speed)?;
        speed = self.capped_speed(ctx, pass, speed, repeats)?;
        if let Some(reload_time) = skill.reload_time
            && reload_time > 0.0
        {
            speed = pass.crossbow_speed(ctx, reload_time, speed)?;
        }
        pass.put(ctx, HandStat::Speed, speed)?;
        pass.put(ctx, HandStat::Time, time_of(speed))
    }

    fn capped_speed(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
        mut speed: f64,
        repeats: f64,
    ) -> Result<f64, CalcError> {
        let skill = &pass.skill;
        let skill_cfg = CfgSel::Skill(&pass.at.skill);
        let cooldown = ctx.state().stats(pass.at.actor)?.get(OutStat::Cooldown);
        if let Some(cooldown) = cooldown {
            pass.put(ctx, HandStat::Cooldown, cooldown)?;
            let unlimited = names(["CooldownDoesNotLimitSkillSpeed"]);
            if !pass.mods.flag(ctx, skill_cfg, &unlimited)? {
                speed = cooldown_capped(speed, cooldown, repeats);
            }
        }
        if cooldown.is_some() && skill.self_cast
            || skill.max_hit_rate.is_some()
            || skill.hit_time_override.is_some()
            || skill.hit_rate_limited_by_detonation
        {
            ctx.set_skill_flag(&pass.at.skill, "notAverage", true)?;
            ctx.set_skill_flag(&pass.at.skill, SHOW_AVERAGE, false)?;
            ctx.set_skill_data(&pass.at.skill, SHOW_AVERAGE, ModValue::Bool(false))?;
        }
        let channel = skill_type(self.tables, "Channel")?;
        if !has_type(ctx, &pass.at.skill, channel)? {
            speed = tick_capped(speed, repeats);
        }
        Ok(speed)
    }
}

fn skill_type(tables: Tables<'_>, name: &'static str) -> Result<SkillTypeId, CalcError> {
    let value = tables.constant("SkillType", name)?;
    SkillTypeId::from_pob(value).ok_or(CalcError::MissingData {
        table: "SkillType",
        key: name,
    })
}

fn has_type(ctx: &StageCtx<'_>, skill: &SkillRef, id: SkillTypeId) -> Result<bool, CalcError> {
    Ok(ctx.skill_calc(skill)?.cfg().skill.types.contains(&id))
}

#[derive(Clone, Copy, Debug)]
struct BaseSpeed {
    base_time: f64,
    more: f64,
    repeats: f64,
    hit_chance: f64,
}

#[derive(Clone, Copy, Debug)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "one field per PoB skill flag or data switch the stages read"
)]
struct SkillInputs {
    attack: bool,
    fake_hit: bool,
    warcry: bool,
    self_cast: bool,
    totem: bool,
    brand: bool,
    channel_release: bool,
    both_weapons: bool,
    cannot_be_evaded: bool,
    fixed_cast_time: bool,
    triggered: bool,
    triggered_on_death: bool,
    cast_time_overrides_attack_time: bool,
    combines_hits: bool,
    hit_rate_limited_by_detonation: bool,
    average_burst_hits: Option<f64>,
    cast_time_override: Option<f64>,
    time_override: Option<f64>,
    trigger_time: Option<f64>,
    trigger_rate: Option<f64>,
    attack_speed_multiplier: Option<f64>,
    attack_speed_final: Option<f64>,
    additional_attack_time: Option<f64>,
    channel_time_multiplier: Option<f64>,
    channel_time_override: Option<f64>,
    min_channel_time: Option<f64>,
    max_hit_rate: Option<f64>,
    hit_time_override: Option<f64>,
    hit_time_multiplier: Option<f64>,
    reload_time: Option<f64>,
    bolt_count: Option<f64>,
}

impl SkillInputs {
    fn read(ctx: &StageCtx<'_>, skill: &SkillRef) -> Result<Self, CalcError> {
        let calc = ctx.skill_calc(skill)?;
        let flag = |name| calc.flags.contains(name);
        let truthy = |key| calc.data.truthy(key);
        let number = |key| calc.data.number(key);
        Ok(Self {
            attack: flag("attack"),
            fake_hit: flag("fakeHit"),
            warcry: flag("warcry"),
            self_cast: flag("selfCast"),
            totem: flag("totem"),
            brand: flag("brand"),
            channel_release: flag("channelRelease"),
            both_weapons: flag("bothWeaponAttack"),
            cannot_be_evaded: truthy("cannotBeEvaded"),
            fixed_cast_time: truthy("fixedCastTime"),
            triggered: truthy("triggered"),
            triggered_on_death: truthy("triggeredOnDeath"),
            cast_time_overrides_attack_time: truthy("castTimeOverridesAttackTime"),
            combines_hits: truthy("combinesHitsWhenDualWielding"),
            hit_rate_limited_by_detonation: truthy("hitRateLimitedByDetonation"),
            average_burst_hits: number("averageBurstHits"),
            cast_time_override: number("castTimeOverride"),
            time_override: number("timeOverride"),
            trigger_time: number("triggerTime"),
            trigger_rate: number("triggerRate"),
            attack_speed_multiplier: number("attackSpeedMultiplier"),
            attack_speed_final: number("attackSpeedFinal"),
            additional_attack_time: number("additionalAttackTime"),
            channel_time_multiplier: number("channelTimeMultiplier"),
            channel_time_override: number("channelTimeOverride"),
            min_channel_time: number("minChannelTime"),
            max_hit_rate: number("maxHitRatePerEnemy"),
            hit_time_override: number(HIT_TIME_OVERRIDE),
            hit_time_multiplier: number("hitTimeMultiplier"),
            reload_time: number("reloadTime"),
            bolt_count: number("boltCount"),
        })
    }

    fn wielding(self) -> Wielding {
        match (self.both_weapons, self.combines_hits) {
            (false, _) => Wielding::Single,
            (true, false) => Wielding::Dual,
            (true, true) => Wielding::DualCombined,
        }
    }

    /// The hit time of a skill limited by detonation, from its use time `time`; `None` when no
    /// limit applies. Reports `offence.detonation_limit` when the patch limit is not known.
    fn detonation_hit_time(
        self,
        ctx: &mut StageCtx<'_>,
        actor: ActorRef,
        time: Option<f64>,
    ) -> Result<Option<f64>, CalcError> {
        if !self.hit_rate_limited_by_detonation || self.triggered_on_death {
            return Ok(None);
        }
        let Some(time) = time else {
            return Ok(None);
        };
        let detonation = ctx.state().stats(actor)?.get(OutStat::DetonationTime);
        let Some(detonation) = detonation.filter(|&time| time > 0.0) else {
            return Ok(None);
        };
        let Some(limit) = actor_number(ctx, actor, "ActiveEarthquakeLimit")? else {
            ctx.diagnose(DiagnosticKind::Unsupported {
                mechanic: DETONATION_LIMIT,
            })?;
            return Ok(None);
        };
        Ok((limit > 0.0).then(|| detonation_hit_time(time, detonation, limit)))
    }

    fn channel_time(self, multiplier: f64, speed: f64) -> f64 {
        let stage_speed = self.channel_time_override.map_or(speed, |time| 1.0 / time);
        channel_time(
            multiplier,
            stage_speed,
            self.min_channel_time.unwrap_or(0.0),
        )
    }
}

struct Pass {
    at: OffenceAt,
    stage: StageId,
    mods: Mods,
    enemy: ActorRef,
    skill: SkillInputs,
}

impl Pass {
    fn of(
        ctx: &StageCtx<'_>,
        invocation: &InvocationId,
        stage: StageId,
    ) -> Result<Self, CalcError> {
        let at = OffenceAt::of(invocation)?;
        Ok(Self {
            mods: Mods::skill(ctx, &at.skill)?,
            skill: SkillInputs::read(ctx, &at.skill)?,
            enemy: enemy_of(ctx, at.actor)?,
            at,
            stage,
        })
    }

    fn put(&self, ctx: &mut StageCtx<'_>, stat: HandStat, value: f64) -> Result<(), CalcError> {
        ctx.set_pass_stat(&self.at, stat, value)
    }

    fn put_time(&self, ctx: &mut StageCtx<'_>, time: f64, speed: f64) -> Result<(), CalcError> {
        self.put(ctx, HandStat::Time, time)?;
        self.put(ctx, HandStat::Speed, speed)
    }

    fn missing(&self, stat: &'static str) -> CalcError {
        CalcError::NotANumber {
            stage: self.stage,
            stat,
        }
    }

    fn action_speed(&self, ctx: &StageCtx<'_>) -> Result<f64, CalcError> {
        let speed = actor_number(ctx, self.at.actor, "ActionSpeedMod")?;
        speed.ok_or_else(|| self.missing("ActionSpeedMod"))
    }

    fn totem_action_speed(&self, ctx: &mut StageCtx<'_>) -> Result<f64, CalcError> {
        let actor = Mods::actor(ctx, self.at.actor)?;
        let increased = names(["TotemActionSpeed"]);
        let increased = actor.sum(ctx, ModKind::Inc, CfgSel::Nil, &increased)?;
        let speed = 1.0 + increased / 100.0;
        self.put(ctx, HandStat::TotemActionSpeed, speed)?;
        Ok(speed)
    }

    fn share_accuracy(
        &self,
        ctx: &mut StageCtx<'_>,
        accuracy: Accuracy,
    ) -> Result<Accuracy, CalcError> {
        let shared = names(["Condition:OffHandAccuracyIsMainHandAccuracy"]);
        if !self.mods.flag(ctx, CfgSel::Nil, &shared)? {
            return Ok(accuracy);
        }
        match self.at.hand {
            Some(Hand::MainHand) => {
                let stored = StoredAccuracy {
                    accuracy: accuracy.rating,
                    vs_enemy: accuracy.vs_enemy,
                };
                ctx.set_main_hand_accuracy(self.at.actor, stored)?;
                Ok(accuracy)
            }
            Some(Hand::OffHand) => {
                let call = ctx.offence_call(self.at.actor)?;
                let stored = call.and_then(OffenceCall::main_hand_accuracy);
                Ok(stored.map_or(accuracy, |stored| Accuracy {
                    rating: stored.accuracy,
                    vs_enemy: stored.vs_enemy,
                }))
            }
            None => Ok(accuracy),
        }
    }

    fn compare_with_life(&self, ctx: &mut StageCtx<'_>, accuracy: f64) -> Result<(), CalcError> {
        let life = ctx.state().stats(ActorRef::Player)?.get(OutStat::Life);
        let life = life.ok_or_else(|| self.missing("Life"))?;
        let var = match self.at.hand {
            None => "SkillAccRatingHigherThanMaxLife",
            Some(Hand::MainHand) => "MainHandAccRatingHigherThanMaxLife",
            Some(Hand::OffHand) => "OffHandAccRatingHigherThanMaxLife",
        };
        ctx.set_skill_list_condition(&self.at.skill, VarId::from_pob(var), accuracy > life)
    }

    fn base_time(&self, ctx: &mut StageCtx<'_>, cast_time: Option<f64>) -> Result<f64, CalcError> {
        let cfg = self.at.cfg();
        let speed = names(["Speed"]);
        if !self.skill.attack {
            let cast_time = self.skill.cast_time_override.or(cast_time).unwrap_or(1.0);
            let added = self.mods.sum(ctx, ModKind::Base, cfg, &speed)?;
            return Ok(BaseTime::Cast { cast_time, added }.seconds());
        }
        let source = ctx.pass_source(&self.at)?;
        let (attack_rate, attack_speed_inc) = (source.attack_rate(), source.attack_speed_inc());
        if self.skill.cast_time_overrides_attack_time {
            if let Some(time) = self.skill.cast_time_override {
                return Ok(time);
            }
            let cast_time = cast_time.ok_or_else(|| self.missing("castTime"))?;
            let attack_speed_inc = attack_speed_inc.unwrap_or(0.0);
            return Ok(BaseTime::CastTimeOverride {
                cast_time,
                attack_speed_inc,
            }
            .seconds());
        }
        let skill_cfg = CfgSel::Skill(&self.at.skill);
        let skill_attack_time = names(["SkillAttackTime"]);
        let skill_attack_time = self.mods.modifier(ctx, skill_cfg, &skill_attack_time)?;
        let added = self.mods.sum(ctx, ModKind::Base, cfg, &speed)?;
        Ok(BaseTime::Weapon {
            attack_rate,
            rate_multiplier: self.skill.attack_speed_multiplier.unwrap_or(0.0)
                + self.skill.attack_speed_final.unwrap_or(0.0),
            additional_time: self.skill.additional_attack_time.unwrap_or(0.0),
            added,
            skill_attack_time,
        }
        .seconds())
    }

    fn add_sustainable_trauma(
        &self,
        ctx: &mut StageCtx<'_>,
        speed: BaseSpeed,
    ) -> Result<(), CalcError> {
        let (cfg, skill_cfg) = (self.at.cfg(), CfgSel::Skill(&self.at.skill));
        let mods = self.mods;
        let duration = mods.sum(ctx, ModKind::Base, cfg, &names(["TraumaDuration"]))?;
        let duration = duration * mods.modifier(ctx, skill_cfg, &names(["Duration"]))?;
        let extra_per_hit = mods.sum(ctx, ModKind::Base, cfg, &names(["ExtraTrauma"]))?;
        let per_stack = names(["SpeedPerTrauma"]);
        let increased_per_stack = mods.sum(ctx, ModKind::Inc, skill_cfg, &per_stack)?;
        let stacks = names(["Multiplier:TraumaStacks"]);
        let configured_stacks = mods.sum(ctx, ModKind::Base, skill_cfg, &stacks)?;
        let increased = mods.sum(ctx, ModKind::Inc, cfg, &names(["Speed"]))?;
        let trauma = Trauma {
            base_time: speed.base_time,
            more: speed.more,
            increased,
            action_speed: self.action_speed(ctx)?,
            increased_per_stack,
            configured_stacks,
            extra_per_hit,
            duration,
            hit_chance: speed.hit_chance,
            repeats: speed.repeats,
        };
        let stacks = trauma.sustainable(self.skill.wielding());
        let modifier = NewMod::new("Multiplier:SustainableTraumaStacks", ModKind::Base, stacks)
            .source(TRAUMA_SOURCE);
        ctx.add_skill_mod(&self.at.skill, modifier.build())
    }

    fn default_trauma_stacks(&self, ctx: &mut StageCtx<'_>) -> Result<(), CalcError> {
        let skill_cfg = CfgSel::Skill(&self.at.skill);
        let stacks = names(["Multiplier:TraumaStacks"]);
        if self.mods.sum(ctx, ModKind::Base, skill_cfg, &stacks)? != 0.0 {
            return Ok(());
        }
        let sustainable = names(["Multiplier:SustainableTraumaStacks"]);
        let sustainable = self.mods.sum(ctx, ModKind::Base, skill_cfg, &sustainable)?;
        let modifier = NewMod::new("Multiplier:TraumaStacks", ModKind::Base, sustainable)
            .source(TRAUMA_SOURCE);
        ctx.add_skill_mod(&self.at.skill, modifier.build())
    }

    fn put_channel_time(
        &self,
        ctx: &mut StageCtx<'_>,
        multiplier: f64,
        speed: f64,
    ) -> Result<(), CalcError> {
        let time = self.skill.channel_time(multiplier, speed);
        self.put(ctx, HandStat::ChannelTime, time)?;
        self.put(ctx, HandStat::ChannelSpeed, speed)
    }

    fn crossbow_speed(
        &self,
        ctx: &mut StageCtx<'_>,
        reload_time: f64,
        firing_rate: f64,
    ) -> Result<f64, CalcError> {
        let skill_cfg = CfgSel::Skill(&self.at.skill);
        let bolt_count = self
            .skill
            .bolt_count
            .ok_or_else(|| self.missing("boltCount"))?;
        let ammo = names(["ChanceToNotConsumeAmmo"]);
        let ammo_saved = self.mods.sum(ctx, ModKind::Base, skill_cfg, &ammo)?;
        let instant = names(["InstantReloadChance"]);
        let instant_reload = self.mods.sum(ctx, ModKind::Base, skill_cfg, &instant)?;
        let cycle = Crossbow {
            bolt_count,
            ammo_saved,
            instant_reload,
            reload_time,
        }
        .cycle(firing_rate);
        for (stat, value) in [
            (HandStat::FiringRate, cycle.firing_rate),
            (HandStat::BoltCount, cycle.bolt_count),
            (HandStat::EffectiveBoltCount, cycle.effective_bolt_count),
            (HandStat::ChanceToNotConsumeAmmo, cycle.ammo_saved),
            (HandStat::ChanceToReloadInstantly, cycle.instant_reload),
            (HandStat::TotalFiringTime, cycle.total_firing_time),
            (HandStat::ReloadRate, cycle.reload_rate),
            (HandStat::ReloadTime, cycle.reload_time),
            (HandStat::EffectiveReloadTime, cycle.effective_reload_time),
        ] {
            self.put(ctx, stat, value)?;
        }
        let reloaded = [
            ("Multiplier:BoltsReloadedPastFourSeconds", 4.0),
            ("Multiplier:BoltsReloadedPastEightSeconds", 8.0),
        ];
        let mut config = QueryCfg::table();
        config.source = Some("Config".to_owned());
        let mut bolts = [0.0; 2];
        for ((name, seconds), bolts) in reloaded.into_iter().zip(&mut bolts) {
            let value = (self.mods).override_value(ctx, CfgSel::Given(&config), &names([name]))?;
            *bolts = match value {
                Some(value) => lua_number(&value).ok_or_else(|| self.missing(name))?,
                None => cycle.bolts_reloaded_over(seconds),
            };
        }
        let calc = ctx.skill_calc(&self.at.skill)?;
        let source = calc.cfg().skill.name.clone().unwrap_or_default();
        for ((name, _), bolts) in reloaded.into_iter().zip(bolts) {
            if bolts > 0.0 {
                let modifier = NewMod::new(name, ModKind::Base, bolts).source(&source);
                ctx.replace_skill_mod(&self.at.skill, modifier.build())?;
            }
        }
        Ok(cycle.speed)
    }

    /// Caps a `PlagueBearerStored` pass at one use per charge time.
    fn plague_bearer_limit(&self, ctx: &mut StageCtx<'_>) -> Result<(), CalcError> {
        if pass_number(ctx, &self.at, "PlagueBearerStored")?.is_none() {
            return Ok(());
        }
        let speed = ctx.pass_stat(&self.at, HandStat::Speed)?;
        let speed = speed.ok_or_else(|| self.missing("Speed"))?;
        let charge_time = pass_number(ctx, &self.at, "PlagueBearerChargeTime")?;
        let speed = charge_capped(speed, charge_time);
        let time = if speed > 0.0 { 1.0 / speed } else { 0.0 };
        self.put_time(ctx, time, speed)
    }

    fn hit_time(&self, ctx: &mut StageCtx<'_>) -> Result<(), CalcError> {
        let skill = &self.skill;
        let time = ctx.pass_stat(&self.at, HandStat::Time)?;
        let fixed = hit_time_override(skill.hit_time_override, skill.max_hit_rate);
        if let Some(time) = fixed
            && (!skill.triggered_on_death || skill.max_hit_rate.is_some())
        {
            if skill.max_hit_rate.is_some() && skill.hit_time_override != Some(time) {
                let value = ModValue::Number(time);
                ctx.set_skill_data(&self.at.skill, HIT_TIME_OVERRIDE, value)?;
            }
            let speed = 1.0 / time;
            self.put(ctx, HandStat::HitTime, time)?;
            self.put(ctx, HandStat::HitSpeed, speed)?;
            let unlimited = names(["UnlimitedBrandDuration"]);
            if skill.brand && !self.mods.flag(ctx, CfgSel::Nil, &unlimited)? {
                let duration = pass_number(ctx, &self.at, "Duration")?;
                let duration = duration.ok_or_else(|| self.missing("Duration"))?;
                self.put(ctx, HandStat::BrandTicks, lua::floor(duration * speed))?;
            }
        } else if let Some(time) = skill.detonation_hit_time(ctx, self.at.actor, time)? {
            self.put(ctx, HandStat::HitTime, time)?;
            self.put(ctx, HandStat::HitSpeed, 1.0 / time)?;
        } else if let Some(multiplier) = skill.hit_time_multiplier
            && !skill.triggered_on_death
            && let Some(time) = time
        {
            let minimum = skill.min_channel_time.filter(|_| skill.channel_release);
            let time = hit_time(time, multiplier, minimum);
            let limit = match ctx.pass_stat(&self.at, HandStat::Cooldown)? {
                Some(cooldown) if skill.triggered => HitLimit::CooldownDuring(cooldown),
                Some(cooldown) if !skill.channel_release => HitLimit::CooldownAfter(cooldown),
                _ => HitLimit::None,
            };
            self.put(ctx, HandStat::HitTime, time)?;
            self.put(ctx, HandStat::HitSpeed, hit_speed(time, limit))?;
        }
        Ok(())
    }
}

pub(super) fn names<const N: usize>(names: [&str; N]) -> [ModName; N] {
    names.map(ModName::from_pob)
}

pub(super) fn enemy_of(ctx: &StageCtx<'_>, actor: ActorRef) -> Result<ActorRef, CalcError> {
    let enemy = ctx.state().resolve(actor, ActorLink::Enemy);
    enemy.ok_or(CalcError::UnknownActor {
        actor: ActorRef::Enemy,
    })
}

pub(super) fn actor_number(
    ctx: &StageCtx<'_>,
    actor: ActorRef,
    name: &str,
) -> Result<Option<f64>, CalcError> {
    if let Some(stat) = OutStat::from_pob(name) {
        return Ok(ctx.state().stats(actor)?.get(stat));
    }
    let state = ctx.state();
    let id = state.actor_id(actor)?;
    let name = OutputName::from_pob(name);
    let mut stats = state.world().stats(id).map_err(|source| CalcError::ModDb {
        stage: None,
        source,
    })?;
    Ok(stats
        .find(|(held, _)| **held == name)
        .map(|(_, value)| value))
}

fn pass_number(ctx: &StageCtx<'_>, at: &OffenceAt, name: &str) -> Result<Option<f64>, CalcError> {
    match at.hand {
        None => actor_number(ctx, at.actor, name),
        Some(_) => match HandStat::from_pob(name) {
            Some(stat) => ctx.pass_stat(at, stat),
            None => Ok(None),
        },
    }
}

#[cfg(test)]
mod tests;
