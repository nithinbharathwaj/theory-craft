//! Warcry and exert defaults, Ruthless, Ancestral Boost and empowered attack uptime per pass,
//! `offence.hand_buffs` (M3-15; CalcOffence.lua lines 3581-3961).

// Behaviour reference: Modules/CalcOffence.lua calcs.offence § exerted attacks and warcries,
// Ruthless and Ancestral Boost, empowered and boosted attack uptime (lines 3581-3961) @ 868135ae

use tc_core::calc::hand_buffs::{
    HitCase, RuthlessBlows, RuthlessMode, Uptime, uptime_ratio, uptime_scaled,
};
use tc_core::model::{ModFlags, ModKind, ModName, ModValue, SkillTypeId, VarId};
use tc_data::GameData;

use super::BuffMode;
use super::mods::{Mods, lua_number};
use super::mods::actor_number;
use super::speed::names;
use crate::stages::setup::new_mod::NewMod;
use crate::stages::setup::tables::Tables;
use crate::{
    ActorRef, CalcError, CfgSel, DiagnosticKind, HandStat, InvocationId, OffenceAt, OutFamily,
    OutStat, Stage, StageCtx, StageId,
};

const ID: StageId = StageId::new("offence.hand_buffs");
const WARCRIES: &str = "offence.warcries";
const ANCESTRAL_BOOST: &str = "offence.ancestral_boost";

const INFERNAL_UPTIME: &str = "InfernalCryUptimeRatio";
const BOOST_UPTIMES: [&str; 4] = [
    "AncestralEmpowermentCombinedUptimeRatio",
    "AncestralEmpowermentUptimeRatio",
    "FistOfWarUptimeRatio",
    "AncestralCallUptimeRatio",
];

#[derive(Debug)]
struct Names {
    ruthless_max_count: [ModName; 1],
    ruthless_stun: [ModName; 1],
    fist_of_war: [ModName; 1],
    ancestral_call: [ModName; 1],
    ancestral_empowerment: [ModName; 1],
    max_boosted: [ModName; 1],
    max_empowered: [ModName; 1],
    empowered: [ModName; 1],
    warcry_max_hit: [ModName; 1],
}

impl Names {
    fn new() -> Self {
        Self {
            ruthless_max_count: names(["RuthlessBlowMaxCount"]),
            ruthless_stun: names(["RuthlessBlowStunMultiplier"]),
            fist_of_war: names(["FistOfWarCooldown"]),
            ancestral_call: names(["AncestralCallCooldown"]),
            ancestral_empowerment: names(["AncestralEmpowerment"]),
            max_boosted: names(["MaxBoostedUptimeRatio"]),
            max_empowered: names(["MaxEmpoweredUptimeRatio"]),
            empowered: names(["EmpoweredIncrease"]),
            warcry_max_hit: names(["Condition:WarcryMaxHit"]),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct SkillTypes {
    never_exertable: Option<SkillTypeId>,
    triggered: Option<SkillTypeId>,
    other_thing_uses_skill: Option<SkillTypeId>,
    retaliation: Option<SkillTypeId>,
    melee_single_target: Option<SkillTypeId>,
    melee: Option<SkillTypeId>,
    slam: Option<SkillTypeId>,
    vaal: Option<SkillTypeId>,
    channel: Option<SkillTypeId>,
}

impl SkillTypes {
    fn new(tables: Tables<'_>) -> Result<Self, CalcError> {
        let id = |name| -> Result<Option<SkillTypeId>, CalcError> {
            let value = tables.optional_constant("SkillType", name)?;
            Ok(value.and_then(SkillTypeId::from_pob))
        };
        Ok(Self {
            never_exertable: id("NeverExertable")?,
            triggered: id("Triggered")?,
            other_thing_uses_skill: id("OtherThingUsesSkill")?,
            retaliation: id("Retaliation")?,
            melee_single_target: id("MeleeSingleTarget")?,
            melee: id("Melee")?,
            slam: id("Slam")?,
            vaal: id("Vaal")?,
            channel: id("Channel")?,
        })
    }
}

/// The warcry, exert and Ancestral Boost stage of one calculation.
#[derive(Debug)]
pub struct HandBuffs<'d> {
    data: &'d GameData,
    mode: BuffMode,
    ruthless: Option<RuthlessMode>,
    types: SkillTypes,
    names: Names,
}

impl<'d> HandBuffs<'d> {
    /// The stage in `mode` with the config's Ruthless mode, `None` for one PoB does not
    /// recognise.
    ///
    /// # Errors
    ///
    /// [`CalcError::MissingData`] when the data has no `SkillType` table.
    pub fn new(
        data: &'d GameData,
        mode: BuffMode,
        ruthless: Option<RuthlessMode>,
    ) -> Result<Self, CalcError> {
        Ok(Self {
            data,
            mode,
            ruthless,
            types: SkillTypes::new(Tables::new(data))?,
            names: Names::new(),
        })
    }
}

impl Stage for HandBuffs<'_> {
    fn id(&self) -> StageId {
        ID
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[
            OutFamily::Offence,
            OutFamily::HandOffence,
            OutFamily::OffenceHandBuffs,
        ]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let at = OffenceAt::of(invocation)?;
        let pass = Pass {
            mods: Mods::skill(ctx, &at.skill)?,
            at,
        };
        self.warcries(ctx, &pass)?;
        for stat in [
            HandStat::FistOfWarDamageEffect,
            HandStat::AncestralCallDamageEffect,
            HandStat::AncestralEmpowermentDamageEffect,
            HandStat::AncestralEmpowermentCombinedDamageEffect,
        ] {
            ctx.set_pass_stat(&pass.at, stat, 1.0)?;
        }
        if self.mode.in_combat() {
            self.ruthless(ctx, &pass)?;
            self.ancestral_boost(ctx, &pass)?;
        }
        self.empowered(ctx, &pass)?;
        self.boosted(ctx, &pass)?;
        let id = ctx.state().skill(&pass.at.skill)?.id();
        if self.skill_name(id.as_str())?.as_deref() == Some("Explosive Arrow") {
            let mechanic = "skill.embedded_function";
            ctx.diagnose(DiagnosticKind::Unsupported { mechanic })?;
        }
        Ok(())
    }
}

struct Pass {
    mods: Mods,
    at: OffenceAt,
}

impl Pass {
    fn sum(
        &self,
        ctx: &mut StageCtx<'_>,
        kind: ModKind,
        name: &[ModName],
    ) -> Result<f64, CalcError> {
        self.mods.sum(ctx, kind, self.at.cfg(), name)
    }

    fn flag(&self, ctx: &mut StageCtx<'_>, name: &[ModName]) -> Result<bool, CalcError> {
        self.mods.flag(ctx, self.at.cfg(), name)
    }

    fn max_hit(&self, ctx: &mut StageCtx<'_>, names: &Names) -> Result<HitCase, CalcError> {
        let max = self.mods.flag(ctx, CfgSel::Nil, &names.warcry_max_hit)?;
        Ok(if max { HitCase::Max } else { HitCase::Average })
    }

    fn has(&self, ctx: &StageCtx<'_>, id: Option<SkillTypeId>) -> Result<bool, CalcError> {
        let types = &ctx.skill_calc(&self.at.skill)?.cfg().skill.types;
        Ok(id.is_some_and(|id| types.contains(&id)))
    }
}

const fn not_a_number(stat: &'static str) -> CalcError {
    CalcError::NotANumber { stage: ID, stat }
}

impl HandBuffs<'_> {
    fn skill_name(&self, id: &str) -> Result<Option<Box<str>>, CalcError> {
        let record = self.data.skill(id).map_err(CalcError::SkillData)?;
        Ok(record.map(|record| record.name))
    }

    fn warcries(&self, ctx: &mut StageCtx<'_>, pass: &Pass) -> Result<(), CalcError> {
        let actor = pass.at.actor;
        for (stat, value) in [
            (OutStat::OffensiveWarcryEffect, 1.0),
            (OutStat::MaxOffensiveWarcryEffect, 1.0),
            (OutStat::TheoreticalOffensiveWarcryEffect, 1.0),
            (OutStat::TheoreticalMaxOffensiveWarcryEffect, 1.0),
            (OutStat::RallyingHitEffect, 1.0),
            (OutStat::AilmentWarcryEffect, 1.0),
            (OutStat::GlobalWarcryUptimeRatio, 0.0),
        ] {
            ctx.set_stat(actor, stat, value)?;
        }
        let types = self.types;
        if !self.mode.has_buffs()
            || pass.has(ctx, types.never_exertable)?
            || pass.has(ctx, types.triggered)?
            || pass.has(ctx, types.other_thing_uses_skill)?
            || pass.has(ctx, types.retaliation)?
        {
            return Ok(());
        }
        if self.uses_a_warcry(ctx, pass)? {
            ctx.diagnose(DiagnosticKind::Unsupported { mechanic: WARCRIES })?;
        }
        if pass.max_hit(ctx, &self.names)? == HitCase::Max {
            let skill = &pass.at.skill;
            ctx.set_skill_data(skill, "showAverage", ModValue::Bool(true))?;
            ctx.set_skill_flag(skill, "showAverage", true)?;
            ctx.set_skill_flag(skill, "notAverage", false)?;
        }
        Ok(())
    }

    fn uses_a_warcry(&self, ctx: &mut StageCtx<'_>, pass: &Pass) -> Result<bool, CalcError> {
        let types = self.types;
        if pass.at.actor != ActorRef::Player {
            return Ok(true);
        }
        let effects: Vec<Box<str>> = ctx
            .state()
            .effects()
            .iter()
            .map(|effect| effect.skill.id.clone())
            .collect();
        ctx.charge_iter(effects.len())?;
        for id in &effects {
            let needs = match self.skill_name(id)?.as_deref() {
                Some("Ancestral Cry") => Some(types.melee_single_target),
                Some("Infernal Cry" | "Intimidating Cry" | "Rallying Cry") => Some(types.melee),
                Some("Seismic Cry") => Some(types.slam),
                Some("Battlemage's Cry") => Some(None),
                _ => None,
            };
            match needs {
                Some(None) => return Ok(true),
                Some(Some(id)) if pass.has(ctx, Some(id))? => return Ok(true),
                Some(_) | None => {}
            }
        }
        Ok(false)
    }

    fn ruthless(&self, ctx: &mut StageCtx<'_>, pass: &Pass) -> Result<(), CalcError> {
        let names = &self.names;
        let max_count = pass.sum(ctx, ModKind::Base, &names.ruthless_max_count)?;
        let blows = if max_count > 0.0 && !self.mirage_only(ctx, pass, max_count)? {
            let mode = self.ruthless.ok_or(not_a_number("ruthlessBlowChance"))?;
            RuthlessBlows::new(max_count, mode)
        } else {
            RuthlessBlows::NONE
        };
        if let Some(more) = blows.dps_more {
            let dps = NewMod::new("DPS", ModKind::More, more).source("Only Ruthless Blows");
            ctx.add_skill_mod(&pass.at.skill, dps.build())?;
        }
        let multiplier = pass.sum(ctx, ModKind::Base, &names.ruthless_stun)?;
        let stun = blows.stun_buildup_more(multiplier);
        let stun = NewMod::new("EnemyHeavyStunBuildup", ModKind::More, stun);
        ctx.add_skill_mod(&pass.at.skill, stun.source("Ruthless Blows").build())
    }

    fn mirage_only(
        &self,
        ctx: &StageCtx<'_>,
        pass: &Pass,
        max_count: f64,
    ) -> Result<bool, CalcError> {
        let calc = ctx.skill_calc(&pass.at.skill)?;
        let mirage = VarId::from_pob("usedByMirage");
        let used_by_mirage = calc
            .cfg()
            .skill_conditions()
            .any(|(var, value)| *var == mirage && value);
        if !used_by_mirage {
            return Ok(false);
        }
        let uses = match calc.data.get("mirageUses") {
            None | Some(ModValue::Bool(false)) => 0.0,
            Some(uses) => lua_number(uses).ok_or(not_a_number("mirageUses"))?,
        };
        Ok(uses <= max_count)
    }

    fn ancestral_boost(&self, ctx: &mut StageCtx<'_>, pass: &Pass) -> Result<(), CalcError> {
        let (names, types) = (&self.names, self.types);
        let actor = pass.at.actor;
        let fist_of_war = pass.sum(ctx, ModKind::Base, &names.fist_of_war)?;
        ctx.set_stat(actor, OutStat::FistOfWarCooldown, fist_of_war)?;
        let not_vaal_or_used =
            !pass.has(ctx, types.vaal)? && !pass.has(ctx, types.other_thing_uses_skill)?;
        let slam = pass.has(ctx, types.slam)? && not_vaal_or_used;
        let empowerment = pass.flag(ctx, &names.ancestral_empowerment)?;
        let mut boosted = slam && (empowerment || fist_of_war != 0.0);
        let ancestral_call = pass.sum(ctx, ModKind::Base, &names.ancestral_call)?;
        ctx.set_stat(actor, OutStat::AncestralCallCooldown, ancestral_call)?;
        boosted |= ancestral_call != 0.0 && not_vaal_or_used && !pass.has(ctx, types.channel)?;
        if boosted {
            let mechanic = ANCESTRAL_BOOST;
            ctx.diagnose(DiagnosticKind::Unsupported { mechanic })?;
        }
        Ok(())
    }

    fn uptime(
        &self,
        ctx: &StageCtx<'_>,
        pass: &Pass,
        stat: OutStat,
        sources: &[&str],
        forced: bool,
    ) -> Result<f64, CalcError> {
        let actor = pass.at.actor;
        let earlier = ctx.state().stats(actor)?.get(stat);
        let sources = sources
            .iter()
            .map(|source| actor_number(ctx, actor, source))
            .collect::<Result<Vec<_>, _>>()?;
        let uptime = if forced {
            Uptime::Full
        } else {
            Uptime::Sources
        };
        Ok(uptime_ratio(earlier, &sources, uptime))
    }

    fn empowered(&self, ctx: &mut StageCtx<'_>, pass: &Pass) -> Result<(), CalcError> {
        let names = &self.names;
        let actor = pass.at.actor;
        let forced = pass.flag(ctx, &names.max_boosted)? || pass.flag(ctx, &names.max_empowered)?;
        let sources: Vec<&str> = [INFERNAL_UPTIME].into_iter().chain(BOOST_UPTIMES).collect();
        let stat = OutStat::ExertedAttackUptimeRatio;
        let ratio = self.uptime(ctx, pass, stat, &sources, forced)?;
        ctx.set_stat(actor, stat, ratio)?;
        let calculated = OutStat::ExertedAttackUptimeRatioCalculated;
        if ratio <= 0.0 || ctx.state().stats(actor)?.flag(calculated) == Some(true) {
            return Ok(());
        }
        let increased = pass.sum(ctx, ModKind::Inc, &names.empowered)?;
        let (inc, source) = match pass.max_hit(ctx, names)? {
            HitCase::Max => (increased, "Empowered Attacks"),
            HitCase::Average => (
                uptime_scaled(increased, ratio, HitCase::Average),
                "Uptime Scaled Empowered Attacks",
            ),
        };
        let damage = NewMod::new("Damage", ModKind::Inc, inc).source(source);
        ctx.add_skill_mod(&pass.at.skill, damage.flags(ModFlags::ATTACK).build())?;
        let skill_cfg = CfgSel::Skill(&pass.at.skill);
        let average = pass.mods.modifier(ctx, skill_cfg, &names.empowered)?;
        ctx.set_stat(actor, OutStat::ExertedAttackAvgDmg, average)?;
        let hit_effect = average * ratio / 100.0;
        ctx.set_stat(actor, OutStat::ExertedAttackHitEffect, hit_effect)?;
        ctx.set_stat(actor, OutStat::ExertedAttackMaxHitEffect, average)?;
        ctx.set_flag(actor, calculated, true)
    }

    fn boosted(&self, ctx: &mut StageCtx<'_>, pass: &Pass) -> Result<(), CalcError> {
        let forced = pass.flag(ctx, &self.names.max_boosted)?;
        let stat = OutStat::BoostedAttackUptimeRatio;
        let ratio = self.uptime(ctx, pass, stat, &BOOST_UPTIMES, forced)?;
        ctx.set_stat(pass.at.actor, stat, ratio)?;
        if ratio > 0.0 {
            let mechanic = ANCESTRAL_BOOST;
            ctx.diagnose(DiagnosticKind::Unsupported { mechanic })?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
