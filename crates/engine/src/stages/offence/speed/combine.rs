//! The DPS multipliers of repeats and Snipe, Trauma, and the hit chance and speed of both hands
//! combined, `offence.combine_speed`.

// Behaviour reference: Modules/CalcOffence.lua calcs.offence § other misc DPS multipliers and
// combine hit chance and attack speed (lines 3420-3586) @ 60e8e7c4

use tc_core::calc::hands::{Combine, PerHand, Wielding};
use tc_core::calc::pob_math::lua;
use tc_core::calc::speed::{HitLimit, hit_speed, hit_time, time_of};
use tc_core::model::{ModKind, VarId};
use tc_data::GameData;

use super::{SkillInputs, has_type, names, skill_type};
use crate::stages::offence::mods::{Mods, actor_number, lua_number};
use crate::stages::setup::new_mod::NewMod;
use crate::stages::setup::tables::Tables;
use crate::{
    ActorRef, CalcError, CfgSel, Hand, HandStat, InvocationId, OffenceAt, OutFamily, OutStat,
    Stage, StageCtx, StageId,
};

/// The config tab's repeat mode, PoB's `configInput.repeatMode`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RepeatMode {
    /// `NONE`.
    None,
    /// `AVERAGE`.
    Average,
    /// `FINAL`: only the final repeat counts.
    Final,
    /// `FINAL_DPS`: every hit uses the final repeat's damage.
    FinalDps,
}

impl RepeatMode {
    /// The mode of the config input, as speed compares it: any value other than `NONE`,
    /// `AVERAGE` and `FINAL`, or none, behaves as `FINAL_DPS`.
    #[must_use]
    pub fn from_input(input: Option<&str>) -> Self {
        match input {
            Some("NONE") => Self::None,
            Some("AVERAGE") => Self::Average,
            Some("FINAL") => Self::Final,
            _ => Self::FinalDps,
        }
    }
}

const COMBINED: [(HandStat, OutStat, Combine); 7] = [
    (
        HandStat::AccuracyHitChance,
        OutStat::AccuracyHitChance,
        Combine::Average,
    ),
    (HandStat::HitChance, OutStat::HitChance, Combine::Average),
    (
        HandStat::AccuracyHitChanceUncapped,
        OutStat::AccuracyHitChanceUncapped,
        Combine::Average,
    ),
    (HandStat::Speed, OutStat::Speed, Combine::HarmonicMean),
    (HandStat::HitSpeed, OutStat::HitSpeed, Combine::Or),
    (HandStat::HitTime, OutStat::HitTime, Combine::Or),
    (HandStat::TriggerTime, OutStat::TriggerTime, Combine::Or),
];

/// The skill-level speed section after loop A, `offence.combine_speed`.
#[derive(Debug)]
pub struct CombineSpeed<'d> {
    tables: Tables<'d>,
    repeat_mode: RepeatMode,
}

impl<'d> CombineSpeed<'d> {
    /// The stage reading `data`, with the config's `repeat_mode`.
    #[must_use]
    pub fn new(data: &'d GameData, repeat_mode: RepeatMode) -> Self {
        Self {
            tables: Tables::new(data),
            repeat_mode,
        }
    }
}

impl Stage for CombineSpeed<'_> {
    fn id(&self) -> StageId {
        StageId::new("offence.combine_speed")
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[OutFamily::Offence, OutFamily::OffenceSpeed]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let at = OffenceAt::of(invocation)?;
        let mods = Mods::skill(ctx, &at.skill)?;
        let skill_cfg = CfgSel::Skill(&at.skill);
        let final_repeat = mods.flag(ctx, CfgSel::Nil, &names(["OnlyFinalRepeat"]))?;
        if self.repeat_mode == RepeatMode::Final || final_repeat {
            let repeats = ctx.state().stats(at.actor)?.get(OutStat::Repeats);
            let more = -100.0 / repeats.unwrap_or(1.0);
            let modifier = NewMod::new("DPS", ModKind::More, more).source("Only Final Repeat");
            ctx.add_skill_mod(&at.skill, modifier.build())?;
        }
        if mods.flag(ctx, CfgSel::Nil, &names(["TriggeredBySnipe"]))? {
            ctx.set_skill_flag(&at.skill, "channelRelease", true)?;
        }
        if mods.flag(ctx, CfgSel::Nil, &names(["HasTrauma"]))? {
            let stacks = names(["Multiplier:SustainableTraumaStacks"]);
            let stacks = mods.sum(ctx, ModKind::Base, skill_cfg, &stacks)?;
            ctx.set_stat(at.actor, OutStat::SustainableTrauma, stacks)?;
        }
        for name in [
            "Multiplier:TraumaStacks",
            "Multiplier:VoltaxicWaitingStages",
        ] {
            let stages = mods.sum(ctx, ModKind::Base, CfgSel::Nil, &names([name]))?;
            add_buff_on_self(ctx, at.actor, stages)?;
        }
        let skill = SkillInputs::read(ctx, &at.skill)?;
        if skill.attack {
            self.combine_hands(ctx, &at, mods, skill)?;
        }
        let quantity = names(["QuantityMultiplier"]);
        let quantity = lua::max(mods.sum(ctx, ModKind::Base, skill_cfg, &quantity)?, 1.0);
        if quantity > 1.0 {
            ctx.set_stat(at.actor, OutStat::QuantityMultiplier, quantity)?;
        }
        if has_type(
            ctx,
            &at.skill,
            skill_type(self.tables, "UsableWhileMoving")?,
        )? {
            self.movement_while_using(ctx, &at, mods)?;
        }
        Ok(())
    }
}

/// PoB's `combineStat` for each of `combined` in order: `actor`'s stat from its hand tables,
/// unless both are missing with one hand attacking.
pub(in crate::stages::offence) fn combine_stats(
    ctx: &mut StageCtx<'_>,
    actor: ActorRef,
    wielding: Wielding,
    combined: &[(HandStat, OutStat, Combine)],
) -> Result<(), CalcError> {
    for &(hand_stat, stat, mode) in combined {
        let stats = ctx.state().stats(actor)?;
        let hands = PerHand {
            main_hand: stats.hand(Hand::MainHand, hand_stat),
            off_hand: stats.hand(Hand::OffHand, hand_stat),
        };
        if let Some(value) = mode.apply(hands, wielding) {
            ctx.set_stat(actor, stat, value)?;
        }
    }
    Ok(())
}

fn add_buff_on_self(ctx: &mut StageCtx<'_>, actor: ActorRef, value: f64) -> Result<(), CalcError> {
    let var = VarId::from_pob("BuffOnSelf");
    let current = {
        let state = ctx.state();
        let store = state.mod_db(actor)?;
        let mut held = state
            .world()
            .multipliers(store)
            .map_err(|source| CalcError::ModDb {
                stage: None,
                source,
            })?;
        held.find(|(name, _)| **name == var).map_or(0.0, |(_, v)| v)
    };
    ctx.set_multiplier(actor, var, current + value)
}

impl CombineSpeed<'_> {
    fn combine_hands(
        &self,
        ctx: &mut StageCtx<'_>,
        at: &OffenceAt,
        mods: Mods,
        skill: SkillInputs,
    ) -> Result<(), CalcError> {
        let actor = at.actor;
        combine_stats(ctx, actor, skill.wielding(), &COMBINED)?;
        let speed = ctx.state().stats(actor)?.get(OutStat::Speed);
        let time = time_of(speed.ok_or_else(|| self.missing("Speed"))?);
        ctx.set_stat(actor, OutStat::Time, time)?;
        if time > 1.0 {
            let modifier = NewMod::new("Condition:OneSecondAttackTime", ModKind::Flag, true);
            ctx.add_mod(actor, modifier.build())?;
        }
        if mods.flag(ctx, CfgSel::Nil, &names(["UseOffhandAttackSpeed"]))? {
            let stats = ctx.state().stats(actor)?;
            let off_hand = |stat| stats.hand(Hand::OffHand, stat);
            let speed = off_hand(HandStat::Speed).ok_or_else(|| self.missing("Speed"))?;
            let time = off_hand(HandStat::Time).ok_or_else(|| self.missing("Time"))?;
            ctx.set_stat(actor, OutStat::Speed, speed)?;
            ctx.set_stat(actor, OutStat::Time, time)?;
        }
        if let Some(multiplier) = skill.channel_time_multiplier {
            let speed = ctx.state().stats(actor)?.get(OutStat::Speed);
            let speed = speed.ok_or_else(|| self.missing("Speed"))?;
            let time = skill.channel_time(multiplier, speed);
            ctx.set_stat(actor, OutStat::ChannelTime, time)?;
            ctx.set_stat(actor, OutStat::ChannelSpeed, speed)?;
        }
        self.combined_hit_time(ctx, actor, skill)
    }

    fn combined_hit_time(
        &self,
        ctx: &mut StageCtx<'_>,
        actor: ActorRef,
        skill: SkillInputs,
    ) -> Result<(), CalcError> {
        if skill.triggered_on_death {
            return Ok(());
        }
        let stats = ctx.state().stats(actor)?;
        let (time, cooldown) = (stats.get(OutStat::Time), stats.get(OutStat::Cooldown));
        if let Some(hit_time) = skill.hit_time_override {
            ctx.set_stat(actor, OutStat::HitTime, hit_time)?;
            ctx.set_stat(actor, OutStat::HitSpeed, 1.0 / hit_time)
        } else if let Some(hit_time) = skill.detonation_hit_time(ctx, actor, time)? {
            ctx.set_stat(actor, OutStat::HitTime, hit_time)?;
            ctx.set_stat(actor, OutStat::HitSpeed, 1.0 / hit_time)
        } else if let Some(time) = skill.time_override {
            ctx.set_stat(actor, OutStat::Time, time)
        } else if let Some(multiplier) = skill.hit_time_multiplier
            && let Some(time) = time
        {
            let minimum = skill.min_channel_time.filter(|_| skill.channel_release);
            let hit_time = hit_time(time, multiplier, minimum);
            let limit = match cooldown {
                Some(cooldown) if skill.triggered => HitLimit::CooldownDuring(cooldown),
                Some(cooldown) => HitLimit::CooldownAfter(cooldown),
                None => HitLimit::ServerTick,
            };
            ctx.set_stat(actor, OutStat::HitTime, hit_time)?;
            ctx.set_stat(actor, OutStat::HitSpeed, hit_speed(hit_time, limit))
        } else {
            Ok(())
        }
    }

    fn movement_while_using(
        &self,
        ctx: &mut StageCtx<'_>,
        at: &OffenceAt,
        mods: Mods,
    ) -> Result<(), CalcError> {
        let skill_cfg = CfgSel::Skill(&at.skill);
        let penalty = names(["MovementSpeedPenalty"]);
        let scaler = mods.scaler(ctx, skill_cfg, &penalty)?;
        let penalty = match mods.override_value(ctx, skill_cfg, &penalty)? {
            Some(value) => {
                lua_number(&value).ok_or_else(|| self.missing("MovementSpeedPenalty"))?
            }
            None => scaler.factor(),
        };
        let penalty = lua::max(0.0, penalty);
        let base = mods.modifier(ctx, skill_cfg, &names(["SkillMovementSpeed"]))?;
        let total = (1.0 - base) * penalty;
        let movement = actor_number(ctx, at.actor, "MovementSpeedMod")?;
        let movement = movement.ok_or_else(|| self.missing("MovementSpeedMod"))?;
        ctx.set_stat(
            at.actor,
            OutStat::MovementSpeedWhileUsingSkill,
            (1.0 - total) * movement,
        )?;
        let percent = (1.0 - total) * 100.0;
        ctx.set_stat(
            at.actor,
            OutStat::MovementSpeedWhileUsingSkillPercent,
            percent,
        )
    }

    fn missing(&self, stat: &'static str) -> CalcError {
        CalcError::NotANumber {
            stage: self.id(),
            stat,
        }
    }
}
