//! Reports `fulldps.ailments` when a Full DPS round's skill could add ailment or damage over
//! time DPS that the harvest does not hold yet. It over-reports on purpose: it computes no DPS,
//! and any possible source counts.
//!
//! `DealNoDamageOverTime` on the skill suppresses the report. Otherwise any of these raises it:
//!
//! - the skill's data has `decay`, or a positive `<Type>Dot` or `<Type>DotIfDecay`;
//! - the actor has `DropsBurningGround`;
//! - a hit skill can inflict a damaging ailment in any of its passes.
//!
//! A damage type with a positive stored hit or critical hit carries an ailment `<A>` if `<A>`
//! scales from it and no `<Type>Cannot<A>` applies, or, for any other type, if `<Type>Can<A>` or
//! `Can<A>` applies. `Cannot<A>` rules the ailment out. Bleed and Poison also need a flat chance:
//! a positive sum of `<A>Chance`, `AilmentChance` and the enemy's `Self<A>Chance`, or an
//! `<A>Chance` override, read with the `CriticalStrike` condition off and then on.

// Behaviour reference: Modules/Calcs.lua harvestFields (line 152); Modules/CalcOffence.lua
// calcs.offence § can deal damage over time (line 2577), § canDoAilment (lines 5348-5365),
// § damaging ailments (lines 5546-5554), § flat ailment chance on hit and on crit
// (lines 5884-5901), § scaling ailment chance (lines 5967-5999), § damaging ailment types
// (lines 6019-6030), § decay (line 6335), § burning ground (lines 6380-6381), § skill damage
// over time (lines 6454-6466) @ 868135ae

use tc_core::calc::damage::{DamageType, DamageTypeMap};
use tc_core::model::{ModKind, ModName, VarId};
use tc_data::GameData;

use crate::offence::hit_damage::stats::type_stats;
use crate::offence::mods::Mods;
use crate::offence::speed::enemy_of;
use crate::offence::{OffencePass, PassList};
use crate::{
    CalcError, CfgSel, DiagnosticKind, InvocationId, OffenceAt, OutFamily, SkillData, Stage,
    StageCtx, StageId,
};

const AILMENTS: &str = "fulldps.ailments";

const FLAT_CHANCE: [&str; 2] = ["Bleed", "Poison"];

#[derive(Debug)]
struct DamagingAilment<'d> {
    scales_from: &'d [DamageType],
    cannot: [ModName; 1],
    type_cannot: DamageTypeMap<[ModName; 1]>,
    can: DamageTypeMap<[ModName; 2]>,
    chance: Option<FlatChance>,
}

impl DamagingAilment<'_> {
    fn carried_by(
        &self,
        ctx: &mut StageCtx<'_>,
        at: &OffenceAt,
        skill: Mods,
        kind: DamageType,
    ) -> Result<bool, CalcError> {
        if self.scales_from.contains(&kind) {
            Ok(!skill.flag(ctx, at.cfg(), &self.type_cannot[kind])?)
        } else {
            skill.flag(ctx, at.cfg(), &self.can[kind])
        }
    }
}

#[derive(Debug)]
struct FlatChance {
    base: [ModName; 2],
    overridden: [ModName; 1],
    enemy: [ModName; 1],
    critical_strike: VarId,
}

impl FlatChance {
    fn any(&self, ctx: &mut StageCtx<'_>, at: &OffenceAt, skill: Mods) -> Result<bool, CalcError> {
        let enemy = Mods::actor(ctx, enemy_of(ctx, at.actor)?)?;
        let enemy = enemy.sum(ctx, ModKind::Base, CfgSel::Nil, &self.enemy)?;
        let calc = ctx.skill_calc(&at.skill)?;
        let pass = match at.hand {
            Some(hand) => calc
                .hand_cfg(hand)
                .ok_or(CalcError::NoPassSource { hand })?,
            None => calc.cfg(),
        };
        let mut cfg = pass.clone();
        for crit in [false, true] {
            cfg.set_skill_condition(self.critical_strike, crit);
            let given = CfgSel::Given(&cfg);
            if skill.sum(ctx, ModKind::Base, given, &self.base)? + enemy > 0.0
                || (skill.override_value(ctx, given, &self.overridden)?).is_some()
            {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

type DotKeys = [Box<str>; 2];

/// `fulldps.dot_sources`, run after each Full DPS round's offence for the round's skill: reports
/// `fulldps.ailments` if the skill has a source of ailment or damage over time DPS. It
/// over-reports on purpose and writes no output.
#[derive(Debug)]
pub struct DotSources<'d> {
    ailments: Box<[DamagingAilment<'d>]>,
    dot_keys: DamageTypeMap<DotKeys>,
    no_dot: [ModName; 1],
    burning_ground: [ModName; 1],
}

impl<'d> DotSources<'d> {
    /// The stage, with the damaging ailments of `data`.
    #[must_use]
    pub fn new(data: &'d GameData) -> Self {
        let ailments = (data.ailments().default_damage.iter())
            .filter(|ailment| ailment.damage_type.is_some())
            .map(|ailment| {
                let name = &*ailment.name;
                let named = |kind: DamageType, verb: &str| {
                    ModName::from_pob(&format!("{}{verb}{name}", kind.name()))
                };
                DamagingAilment {
                    scales_from: &ailment.scales_from,
                    cannot: [ModName::from_pob(&format!("Cannot{name}"))],
                    type_cannot: DamageTypeMap::from_fn(|kind| [named(kind, "Cannot")]),
                    can: DamageTypeMap::from_fn(|kind| {
                        [named(kind, "Can"), ModName::from_pob(&format!("Can{name}"))]
                    }),
                    chance: FLAT_CHANCE.contains(&name).then(|| FlatChance {
                        base: [
                            ModName::from_pob(&format!("{name}Chance")),
                            ModName::from_pob("AilmentChance"),
                        ],
                        overridden: [ModName::from_pob(&format!("{name}Chance"))],
                        enemy: [ModName::from_pob(&format!("Self{name}Chance"))],
                        critical_strike: VarId::from_pob("CriticalStrike"),
                    }),
                }
            })
            .collect();
        Self {
            ailments,
            dot_keys: DamageTypeMap::from_fn(|kind| {
                let kind = kind.name();
                [
                    format!("{kind}Dot").into(),
                    format!("{kind}DotIfDecay").into(),
                ]
            }),
            no_dot: [ModName::from_pob("DealNoDamageOverTime")],
            burning_ground: [ModName::from_pob("DropsBurningGround")],
        }
    }

    fn skill_dot(&self, data: &SkillData) -> bool {
        let positive = |key: &str| data.number(key).is_some_and(|value| value > 0.0);
        data.truthy("decay")
            || (self.dot_keys.iter()).any(|(_, keys)| keys.iter().any(|key| positive(key)))
    }

    fn inflicts_any(
        &self,
        ctx: &mut StageCtx<'_>,
        at: &OffenceAt,
        passes: PassList,
        skill: Mods,
    ) -> Result<bool, CalcError> {
        for pass in passes.passes() {
            let at = OffenceAt {
                hand: match pass {
                    OffencePass::Skill => None,
                    OffencePass::Hand(hand) => Some(hand),
                },
                ..at.clone()
            };
            ctx.charge_iter(self.ailments.len())?;
            for ailment in &self.ailments {
                if inflicts(ctx, &at, skill, ailment)? {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }
}

fn inflicts(
    ctx: &mut StageCtx<'_>,
    at: &OffenceAt,
    skill: Mods,
    ailment: &DamagingAilment<'_>,
) -> Result<bool, CalcError> {
    ctx.charge_iter(DamageType::ALL.len())?;
    let mut damage = false;
    for kind in DamageType::ALL {
        let stats = type_stats(kind);
        let mut dealt = false;
        for stat in [stats.stored_hit.max, stats.stored_crit.max] {
            dealt |= ctx.pass_stat(at, stat)?.is_some_and(|value| value > 0.0);
        }
        if dealt && ailment.carried_by(ctx, at, skill, kind)? {
            damage = true;
            break;
        }
    }
    if !damage || skill.flag(ctx, at.cfg(), &ailment.cannot)? {
        return Ok(false);
    }
    let Some(chance) = &ailment.chance else {
        return Ok(true);
    };
    chance.any(ctx, at, skill)
}

impl Stage for DotSources<'_> {
    fn id(&self) -> StageId {
        StageId::new("fulldps.dot_sources")
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let at = OffenceAt::of(invocation)?;
        let (hits, passes, skill_dot) = match ctx.skill_calc(&at.skill) {
            Ok(calc) => (
                calc.flags.contains("hit"),
                PassList::from(&calc.flags),
                self.skill_dot(&calc.data),
            ),
            Err(CalcError::NoSkillCalc) => return Ok(()),
            Err(err) => return Err(err),
        };
        let skill = Mods::skill(ctx, &at.skill)?;
        if skill.flag(ctx, CfgSel::Skill(&at.skill), &self.no_dot)? {
            return Ok(());
        }
        let actor = Mods::actor(ctx, at.actor)?;
        let found = skill_dot
            || actor.sum(ctx, ModKind::Base, CfgSel::Nil, &self.burning_ground)? > 0.0
            || hits && self.inflicts_any(ctx, &at, passes, skill)?;
        if found {
            ctx.diagnose(DiagnosticKind::Unsupported { mechanic: AILMENTS })?;
        }
        Ok(())
    }
}
