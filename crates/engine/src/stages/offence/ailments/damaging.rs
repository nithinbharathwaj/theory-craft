//! What each damaging ailment deals in one pass, `offence.damaging_ailments`.

// Behaviour reference: Modules/CalcOffence.lua calcs.offence § calcDamagingAilmentOutputs (lines
// 5546-5873), calculate damaging ailment values (lines 6019-6031) @ 868135ae

mod dot_cfg;
mod names;

use tc_core::calc::ailment::{
    AilmentDps, DamagingAilment, HitRate, InflictChance, StackInputs, Stacking, duration,
};
use tc_core::calc::damage::DamageType;
use tc_core::calc::pob_math::lua;
use tc_core::model::{ModKind, ModValue};
use tc_data::GameData;
use tc_moddb::QueryCfg;

use self::names::{AilmentNames, Names};
use super::stats::{range, stats};
use crate::stages::offence::BuffMode;
use crate::stages::offence::mods::{Mods, lua_number};
use crate::stages::offence::resist::EnemyResist;
use crate::stages::offence::speed::enemy_of;
use crate::stages::setup::new_mod::NewMod;
use crate::stages::setup::tables::Tables;
use crate::{
    ActorRef, CalcError, CfgSel, DiagnosticKind, HandStat, InvocationId, OffenceAt, OutFamily,
    OutStat, Stage, StageCtx, StageId,
};

const ID: StageId = StageId::new("offence.damaging_ailments");

/// The mechanic reported when bleed would be calculated, until M5-11.
pub const BLEED: &str = "offence.bleed";

/// The mechanic reported when poison would be calculated, until M5-12.
pub const POISON: &str = "offence.poison";

/// An ailment's game constants (`data.misc`).
#[derive(Clone, Copy, Debug)]
struct Constants {
    percent_base: f64,
    duration_base: f64,
}

/// The damaging ailment stage of one calculation.
#[derive(Debug)]
pub struct DamagingAilments {
    mode: BuffMode,
    cap: f64,
    slow_cap: f64,
    constants: [Constants; 3],
    resist: EnemyResist,
    names: Names,
}

impl DamagingAilments {
    /// The stage in `mode`, with the config's enemy resistances, reading the game constants of
    /// `data`.
    ///
    /// # Errors
    ///
    /// [`CalcError::MissingData`] when the data lacks an ailment's constants or default damage
    /// types, or a resistance limit.
    pub fn new(
        data: &GameData,
        mode: BuffMode,
        enemy_resists: tc_core::calc::damage::DamageTypeMap<Option<f64>>,
    ) -> Result<Self, CalcError> {
        let tables = Tables::new(data);
        let misc = |key| tables.constant("misc", key);
        let constants = |percent, duration| -> Result<Constants, CalcError> {
            Ok(Constants {
                percent_base: misc(percent)?,
                duration_base: misc(duration)?,
            })
        };
        Ok(Self {
            mode,
            cap: misc("DotDpsCap")?,
            slow_cap: misc("BuffExpirationSlowCap")?,
            constants: [
                constants("BleedPercentBase", "BleedDurationBase")?,
                constants("PoisonPercentBase", "PoisonDurationBase")?,
                constants("IgnitePercentBase", "IgniteDurationBase")?,
            ],
            resist: EnemyResist::new(data, enemy_resists)?,
            names: Names::new(tables)?,
        })
    }
}

impl Stage for DamagingAilments {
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
        let pass = Pass {
            mods: Mods::skill(ctx, &at.skill)?,
            enemy: Mods::actor(ctx, enemy_of(ctx, at.actor)?)?,
            player: Mods::actor(ctx, ActorRef::Player)?,
            at,
        };
        for names in &self.names.ailments {
            for kind in self.damage_types(ctx, &pass, names)? {
                self.ailment(ctx, &pass, names, kind)?;
            }
        }
        Ok(())
    }
}

/// The stores and pass one invocation reads.
struct Pass {
    at: OffenceAt,
    mods: Mods,
    enemy: Mods,
    player: Mods,
}

impl Pass {
    fn skill_cfg(&self) -> CfgSel<'_> {
        CfgSel::Skill(&self.at.skill)
    }

    fn stat(&self, ctx: &StageCtx<'_>, stat: HandStat) -> Result<Option<f64>, CalcError> {
        ctx.pass_stat(&self.at, stat)
    }

    fn required(&self, ctx: &StageCtx<'_>, stat: HandStat) -> Result<f64, CalcError> {
        self.stat(ctx, stat)?.ok_or(not_a_number(stat.pob_name()))
    }
}

/// What the stack count of one ailment gives the rest of its calculation.
struct Stacked {
    stacking: Stacking,
    rate: f64,
    duration: f64,
}

impl DamagingAilments {
    /// The damage types the ailment is calculated with: its own when the skill can deal it,
    /// else each type a mod lets inflict it.
    fn damage_types(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
        names: &AilmentNames,
    ) -> Result<Vec<DamageType>, CalcError> {
        let own = names.damage_type;
        if !pass
            .mods
            .flag(ctx, pass.skill_cfg(), &self.names.deal_no[own])?
        {
            return Ok(vec![own]);
        }
        let mut kinds = Vec::new();
        for kind in DamageType::ALL {
            if pass
                .mods
                .flag(ctx, pass.skill_cfg(), &names.type_can[kind])?
            {
                kinds.push(kind);
            }
        }
        Ok(kinds)
    }

    /// One ailment dealing damage of `kind`, when the skill can deal it over time and has a
    /// chance to inflict it.
    fn ailment(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
        names: &AilmentNames,
        kind: DamageType,
    ) -> Result<(), CalcError> {
        let cfg = pass.skill_cfg();
        if pass.mods.flag(ctx, cfg, &self.names.no_dot)?
            || pass.mods.flag(ctx, cfg, &self.names.deal_no[kind])?
        {
            return Ok(());
        }
        let stats = stats(names.ailment);
        let chance = InflictChance {
            on_hit: pass.required(ctx, stats.on_hit)?,
            on_crit: pass.required(ctx, stats.on_crit)?,
        };
        if chance.on_hit + chance.on_crit <= 0.0 {
            return Ok(());
        }
        let mechanic = match names.ailment {
            DamagingAilment::Bleed => BLEED,
            DamagingAilment::Poison => POISON,
            DamagingAilment::Ignite => return self.calculate(ctx, pass, names, kind, chance),
        };
        ctx.diagnose(DiagnosticKind::Unsupported { mechanic })
    }

    fn calculate(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
        names: &AilmentNames,
        kind: DamageType,
        chance: InflictChance,
    ) -> Result<(), CalcError> {
        let ailment = names.ailment;
        let stats = stats(ailment);
        let dot = dot_cfg::dot_cfg(ctx, &pass.at, ailment, kind)?;
        let crit_chance = pass.required(ctx, HandStat::CritChance)?;
        ctx.set_stat(pass.at.actor, stats.per_hit, chance.per_hit(crit_chance))?;
        let max = self.max_stacks(ctx, pass, names)?;
        ctx.set_stat(pass.at.actor, stats.stacks_max.1, max)?;
        let stacked = self.stacks(ctx, pass, names, kind, &dot, chance, crit_chance, max)?;
        let stacking = stacked.stacking;
        ctx.set_stat(pass.at.actor, stats.potential, stacking.potential())?;
        let percent = stacking.potential() * 100.0;
        ctx.set_stat(pass.at.actor, stats.potential_percent, percent)?;
        let roll = stacking.roll_average();
        ctx.set_stat(pass.at.actor, stats.roll_average, roll)?;
        let source = names
            .source
            .range(ctx, &pass.at, |kind| range(ailment, kind))?;
        let ailment_crit = stacking.crit_chance(crit_chance);
        let magnitude = pass
            .mods
            .modifier(ctx, CfgSel::Given(&dot), &self.names.magnitude)?;
        ctx.set_stat(pass.at.actor, stats.magnitude, magnitude)?;
        let percent_base = self.constants(ailment).percent_base * magnitude;
        let application = chance.inflict(crit_chance, source.midpoint()).base * percent_base;
        let strongest = chance.inflict(ailment_crit, source.rolled(roll));
        ctx.set_pass_stat(&pass.at, stats.chance.0, strongest.chance)?;
        let base = strongest.base * percent_base;
        if base > 0.0 {
            self.deal(ctx, pass, names, kind, &dot, base, application, &stacked)?;
        }
        Ok(())
    }

    /// The most stacks that can be active: 1, unless the ailment can stack.
    fn max_stacks(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
        names: &AilmentNames,
    ) -> Result<f64, CalcError> {
        if !pass.mods.flag(ctx, pass.skill_cfg(), &names.can_stack)? {
            return Ok(1.0);
        }
        ctx.set_skill_flag(&pass.at.skill, &names.can_stack_flag, true)?;
        let cfg = pass.at.cfg();
        if let Some(value) = pass.mods.override_value(ctx, cfg, &names.stacks)? {
            return lua_number(&value).ok_or(not_a_number("stacks override"));
        }
        let added = pass.mods.sum(ctx, ModKind::Base, cfg, &names.stacks)?;
        Ok((1.0 + added) * pass.mods.more(ctx, cfg, &names.stacks)?)
    }

    /// The rate, the duration and the stack count, which marks a single ailment on the skill.
    #[expect(
        clippy::too_many_arguments,
        reason = "the ailment's names, its dot cfg and the values PoB's earlier sections leave"
    )]
    fn stacks(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
        names: &AilmentNames,
        kind: DamageType,
        dot: &QueryCfg,
        chance: InflictChance,
        crit_chance: f64,
        max: f64,
    ) -> Result<Stacked, CalcError> {
        let cfg = pass.at.cfg();
        let shared = &self.names;
        let faster = pass.mods.modifier(ctx, cfg, &names.faster)?;
        let enemy_faster = pass
            .enemy
            .sum(ctx, ModKind::Inc, CfgSel::Nil, &names.enemy_faster)?;
        let rate = (faster + enemy_faster / 100.0) / pass.mods.modifier(ctx, cfg, &names.slower)?;
        let skill_duration = ctx
            .skill_calc(&pass.at.skill)?
            .data
            .truthy(&names.skill_duration);
        let base = self.duration_base(ctx, pass, names, skill_duration)?;
        let modifiers = names.duration(kind, skill_duration);
        let own = pass.mods.modifier(ctx, CfgSel::Given(dot), modifiers)?;
        let enemy = pass
            .enemy
            .modifier(ctx, CfgSel::Nil, &names.enemy_duration[kind])?;
        let modifier = lua::max(own * enemy, 0.0);
        let debuff = if self.mode.is_effective() {
            let expire = pass
                .enemy
                .modifier(ctx, pass.skill_cfg(), &shared.expire_faster)?;
            1.0 / lua::max(self.slow_cap, expire)
        } else {
            1.0
        };
        let duration = duration(base, modifier, rate, debuff);
        let stats = stats(names.ailment);
        ctx.set_stat(pass.at.actor, stats.duration, duration)?;
        let inputs = StackInputs {
            application: chance.application(crit_chance),
            hit_chance: pass.required(ctx, HandStat::HitChance)?,
            dps_multiplier: pass.required(ctx, HandStat::DpsMultiplier)?,
            duration,
            rate: self.hit_rate(ctx, pass)?,
            totems: self.totems(ctx, pass)?,
            configured: pass
                .enemy
                .sum(ctx, ModKind::Base, CfgSel::Nil, &names.configured)?,
            max,
        };
        let stacking = inputs.stacking();
        if stacking.single {
            let single = NewMod::new(&names.single, ModKind::Flag, true).source(&names.flag);
            ctx.add_skill_mod(&pass.at.skill, single.build())?;
        }
        Ok(Stacked {
            stacking,
            rate,
            duration,
        })
    }

    /// The base duration: the skill's when the ailment lasts as long as the skill, else the
    /// player's override, else the game's.
    fn duration_base(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
        names: &AilmentNames,
        skill_duration: bool,
    ) -> Result<f64, CalcError> {
        let skill = ctx.skill_calc(&pass.at.skill)?.data.get("duration");
        if skill_duration
            && let Some(value) = skill.filter(|value| **value != ModValue::Bool(false))
        {
            return lua_number(value).ok_or(not_a_number("duration"));
        }
        let player = pass
            .player
            .override_value(ctx, CfgSel::Nil, &names.duration_base)?;
        match player {
            Some(value) => lua_number(&value).ok_or(not_a_number("duration base override")),
            None => Ok(self.constants(names.ailment).duration_base),
        }
    }

    /// How often the skill applies the ailment.
    fn hit_rate(&self, ctx: &StageCtx<'_>, pass: &Pass) -> Result<HitRate, CalcError> {
        if ctx
            .skill_calc(&pass.at.skill)?
            .data
            .truthy("triggeredOnDeath")
        {
            return Ok(HitRate::OnDeath);
        }
        if let Some(cooldown) = pass.stat(ctx, HandStat::Cooldown)? {
            let time = pass
                .stat(ctx, HandStat::HitTime)?
                .or(pass.stat(ctx, HandStat::Time)?);
            let time = time.ok_or(not_a_number("Time"))?;
            return Ok(HitRate::Cooldown { cooldown, time });
        }
        let stats = ctx.state().stats(pass.at.actor)?;
        let speed = stats.get(OutStat::HitSpeed).or(stats.get(OutStat::Speed));
        Ok(HitRate::PerSecond(speed.ok_or(not_a_number("Speed"))?))
    }

    /// The active totems of a totem skill.
    fn totems(&self, ctx: &mut StageCtx<'_>, pass: &Pass) -> Result<Option<f64>, CalcError> {
        if !ctx.skill_calc(&pass.at.skill)?.flags.contains("totem") {
            return Ok(None);
        }
        let names = &self.names;
        if let Some(value) = pass
            .player
            .override_value(ctx, CfgSel::Nil, &names.totems_summoned)?
        {
            return lua_number(&value)
                .map(Some)
                .ok_or(not_a_number("TotemsSummoned"));
        }
        let cfg = pass.skill_cfg();
        let limit = pass
            .mods
            .sum(ctx, ModKind::Base, cfg, &names.totem_limits)?;
        Ok(Some(
            limit * pass.mods.modifier(ctx, cfg, &names.totem_limit)?,
        ))
    }

    /// The enemy's multiplier on the ailment, its effect and what it deals.
    #[expect(
        clippy::too_many_arguments,
        reason = "the ailment's names, its dot cfg and the values its earlier steps give"
    )]
    fn deal(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
        names: &AilmentNames,
        kind: DamageType,
        dot: &QueryCfg,
        base: f64,
        application: f64,
        stacked: &Stacked,
    ) -> Result<(), CalcError> {
        let ailment = names.ailment;
        let stats = stats(ailment);
        let actor = pass.at.actor;
        ctx.set_skill_flag(&pass.at.skill, &names.flag, true)?;
        let effective = self.effective_multiplier(ctx, pass, names, kind, dot)?;
        let effect = pass
            .mods
            .modifier(ctx, CfgSel::Given(dot), &self.names.effect)?;
        let dps = AilmentDps {
            base,
            effect,
            rate: stacked.rate,
            effective,
        };
        let unmitigated = application * effect * dps.rate * stacked.duration;
        ctx.set_stat(actor, stats.unmitigated, unmitigated)?;
        let total = dps.dps(stacked.stacking.active(), self.cap);
        ctx.set_pass_stat(&pass.at, stats.dps.0, total)?;
        if ailment == DamagingAilment::Ignite {
            self.burning_ground(ctx, pass, dps)?;
        }
        let damage = total * stacked.duration;
        ctx.set_stat(actor, stats.damage.1, damage)?;
        if ctx
            .skill_calc(&pass.at.skill)?
            .flags
            .contains(&names.can_stack_flag)
        {
            ctx.set_pass_stat(&pass.at, stats.damage.0, damage)?;
            ctx.set_pass_stat(&pass.at, stats.stacks_max.0, stacked.stacking.max)?;
            ctx.set_pass_stat(&pass.at, stats.total_dps.0, total)?;
        }
        Ok(())
    }

    /// The enemy's multiplier in effective mode: its resistance and damage taken over time of
    /// the type the ailment deals, which a mod can turn into chaos or fire.
    fn effective_multiplier(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
        names: &AilmentNames,
        kind: DamageType,
        dot: &QueryCfg,
    ) -> Result<f64, CalcError> {
        if !self.mode.is_effective() {
            return Ok(1.0);
        }
        let cfg = pass.at.cfg();
        let shared = &self.names;
        let (resisted, taken) = if pass.mods.flag(ctx, cfg, &names.to_chaos)? {
            (DamageType::Chaos, &shared.taken[DamageType::Chaos])
        } else if pass.mods.flag(ctx, cfg, &names.to_fire)? {
            (DamageType::Fire, &shared.fire_taken)
        } else {
            (kind, &shared.taken[kind])
        };
        let dot_sel = CfgSel::Given(dot);
        let resist = self.resist.resist(ctx, resisted, dot_sel)?;
        let increased = pass.enemy.sum(ctx, ModKind::Inc, dot_sel, taken)?;
        let more = pass.enemy.more(ctx, dot_sel, taken)?;
        let effective = (1.0 - resist / 100.0) * (1.0 + increased / 100.0) * more;
        ctx.set_stat(pass.at.actor, stats(names.ailment).eff_mult, effective)?;
        Ok(effective)
    }

    /// The burning ground of an ignite that leaves its damage as ground.
    fn burning_ground(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
        dps: AilmentDps,
    ) -> Result<(), CalcError> {
        let names = &self.names.burning_ground;
        let own = pass.mods.max(ctx, CfgSel::Nil, names)?.unwrap_or(0.0);
        let enemy = pass.enemy.max(ctx, CfgSel::Nil, names)?.unwrap_or(0.0);
        let percent = lua::max(own, enemy);
        if percent > 0.0 {
            let actor = pass.at.actor;
            ctx.set_stat(
                actor,
                OutStat::BurningGroundDPS,
                dps.ground(percent, self.cap),
            )?;
            ctx.set_flag(actor, OutStat::BurningGroundFromIgnite, true)?;
        }
        Ok(())
    }

    const fn constants(&self, ailment: DamagingAilment) -> Constants {
        let [bleed, poison, ignite] = self.constants;
        match ailment {
            DamagingAilment::Bleed => bleed,
            DamagingAilment::Poison => poison,
            DamagingAilment::Ignite => ignite,
        }
    }
}

/// The Lua error PoB raises doing arithmetic on `stat` when it is not a number.
const fn not_a_number(stat: &'static str) -> CalcError {
    CalcError::NotANumber { stage: ID, stat }
}
