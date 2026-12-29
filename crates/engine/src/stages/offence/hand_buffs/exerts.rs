//! The warcries that exert or empower a pass's attack: each one's uptime, Infernal Cry's fire
//! gain and Seismic Cry's area (design note 0034 §2).

// Behaviour reference: Modules/CalcOffence.lua calcs.offence § exerted attacks and warcries
// (lines 3589-3812) @ 868135ae

use tc_core::calc::hand_buffs::HitCase;
use tc_core::calc::pob_math::lua;
use tc_core::model::{ModFlags, ModKind, SkillTypeId};

use super::{HandBuffs, Pass, SkillTypes, WARCRIES, not_a_number};
use crate::stages::offence::mods::{Mods, actor_number};
use crate::stages::offence::skill_data::warcry_times;
use crate::stages::offence::speed::names;
use crate::stages::setup::new_mod::NewMod;
use crate::{ActorRef, CalcError, CfgSel, DiagnosticKind, OutStat, SkillRef, StageCtx};

/// The skill type a warcry needs of the attack it exerts.
#[derive(Clone, Copy, Debug)]
enum Needs {
    MeleeSingleTarget,
    Melee,
    Slam,
}

impl Needs {
    fn of(self, types: SkillTypes) -> Option<SkillTypeId> {
        match self {
            Self::MeleeSingleTarget => types.melee_single_target,
            Self::Melee => types.melee,
            Self::Slam => types.slam,
        }
    }
}

/// What a warcry adds to the attack besides its uptime.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Extra {
    None,
    FireGain,
    Area,
}

/// A warcry the loop calculates, by its granted effect's name.
#[derive(Debug)]
struct Warcry {
    name: &'static str,
    needs: Needs,
    count: &'static str,
    /// Its duration, cooldown, cast time, count and uptime outputs.
    stats: [OutStat; 5],
    calculated: OutStat,
    section: bool,
    extra: Extra,
}

const MODELLED: [Warcry; 3] = [
    Warcry {
        name: "Ancestral Cry",
        needs: Needs::MeleeSingleTarget,
        count: "NumAncestralExerts",
        stats: [
            OutStat::AncestralCryDuration,
            OutStat::AncestralCryCooldown,
            OutStat::AncestralCryCastTime,
            OutStat::AncestralExertsCount,
            OutStat::AncestralUpTimeRatio,
        ],
        calculated: OutStat::AncestralCryCalculated,
        section: false,
        extra: Extra::None,
    },
    Warcry {
        name: "Infernal Cry",
        needs: Needs::Melee,
        count: "NumInfernalEmpowers",
        stats: [
            OutStat::InfernalCryDuration,
            OutStat::InfernalCryCooldown,
            OutStat::InfernalCryCastTime,
            OutStat::InfernalEmpoweredCount,
            OutStat::InfernalCryUptimeRatio,
        ],
        calculated: OutStat::InfernalCryCalculated,
        section: true,
        extra: Extra::FireGain,
    },
    Warcry {
        name: "Seismic Cry",
        needs: Needs::Slam,
        count: "NumSeismicExerts",
        stats: [
            OutStat::SeismicCryDuration,
            OutStat::SeismicCryCooldown,
            OutStat::SeismicCryCastTime,
            OutStat::SeismicExertsCount,
            OutStat::SeismicUpTimeRatio,
        ],
        calculated: OutStat::SeismicCryCalculated,
        section: true,
        extra: Extra::Area,
    },
];

/// The warcries the loop has a branch for that no granted effect at the pin is named after.
const UNMODELLED: [&str; 3] = ["Intimidating Cry", "Rallying Cry", "Battlemage's Cry"];

impl HandBuffs<'_> {
    /// Each of the actor's warcries that exerts the pass's attack, once per skill.
    pub(super) fn exerts(&self, ctx: &mut StageCtx<'_>, pass: &Pass) -> Result<(), CalcError> {
        if pass.at.actor != ActorRef::Player {
            return ctx.diagnose(DiagnosticKind::Unsupported { mechanic: WARCRIES });
        }
        let effects: Vec<(Box<str>, SkillRef)> = ctx
            .state()
            .effects()
            .iter()
            .map(|effect| (effect.skill.id.clone(), effect.skill.mod_list.clone()))
            .collect();
        ctx.charge_iter(effects.len())?;
        for (id, skill) in &effects {
            let Some(name) = self.skill_name(id)? else {
                continue;
            };
            if UNMODELLED.contains(&&*name) {
                ctx.diagnose(DiagnosticKind::Unsupported { mechanic: WARCRIES })?;
                continue;
            }
            let Some(warcry) = MODELLED.iter().find(|warcry| *warcry.name == *name) else {
                continue;
            };
            let calculated = ctx.state().stats(pass.at.actor)?.flag(warcry.calculated);
            if pass.has(ctx, warcry.needs.of(self.types))? && calculated != Some(true) {
                self.exert(ctx, pass, warcry, skill)?;
            }
        }
        Ok(())
    }

    fn exert(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
        warcry: &Warcry,
        skill: &SkillRef,
    ) -> Result<(), CalcError> {
        let actor = pass.at.actor;
        if warcry.section {
            ctx.set_flag(actor, OutStat::CreateWarcryOffensiveCalcSection, true)?;
        }
        let times = warcry_times(ctx, actor, skill, self.data)?;
        let player = Mods::actor(ctx, ActorRef::Player)?;
        let count = player.sum(ctx, ModKind::Base, CfgSel::Nil, &names([warcry.count]))?;
        let speed = actor_number(ctx, actor, "Speed")?.ok_or(not_a_number("Speed"))?;
        let base = lua::min(count / speed / (times.cooldown + times.cast_time), 1.0) * 100.0;
        let uptime = lua::min(100.0, base * times.stored_uses);
        let [duration, cooldown, cast_time, counted, ratio] = warcry.stats;
        for (stat, value) in [
            (duration, times.duration),
            (cooldown, times.cooldown),
            (cast_time, times.cast_time),
            (counted, count),
            (ratio, uptime),
        ] {
            ctx.set_stat(actor, stat, value)?;
        }
        let global = OutStat::GlobalWarcryUptimeRatio;
        let held = ctx.state().stats(actor)?.get(global).unwrap_or(0.0);
        ctx.set_stat(actor, global, held + uptime)?;
        let max_hit = pass.max_hit(ctx, &self.names)? == HitCase::Max;
        match warcry.extra {
            Extra::None => {}
            Extra::FireGain => {
                let fire_names = names(["InfernalExtraFireDamage"]);
                let own = Mods::actor(ctx, actor)?;
                let gain = own.sum(ctx, ModKind::Base, CfgSel::Nil, &fire_names)?;
                if gain > 0.0 {
                    let scale = if max_hit { 100.0 } else { uptime };
                    let fire = NewMod::new("DamageGainAsFire", ModKind::Base, gain * scale / 100.0)
                        .source("Uptime Scaled Infernal Cry")
                        .flags(ModFlags::MELEE);
                    ctx.add_skill_mod(&pass.at.skill, fire.build())?;
                }
            }
            Extra::Area => {
                let area_names = names(["SeismicMoreAoE"]);
                let more = player.sum(ctx, ModKind::Base, CfgSel::Nil, &area_names)?;
                let (value, source) = if max_hit {
                    (more, "Max Seismic Exert AoE")
                } else {
                    (lua::floor(more / 100.0 * uptime), "Avg Seismic Exert AoE")
                };
                let area = NewMod::new("AreaOfEffect", ModKind::More, value).source(source);
                ctx.add_skill_mod(&pass.at.skill, area.build())?;
                if value.abs() > 0.0 {
                    ctx.diagnose(DiagnosticKind::Unsupported { mechanic: WARCRIES })?;
                }
            }
        }
        ctx.set_flag(actor, warcry.calculated, true)
    }
}
