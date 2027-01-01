// Behaviour reference: Modules/Calcs.lua harvestFields (line 152); Modules/CalcOffence.lua
// calcs.offence § can deal damage over time (line 2577), § damaging ailments (lines 5546-5554),
// § flat ailment chance on hit and on crit (lines 5884-5901), § scaling ailment chance (lines 5967-5999), § decay
// (line 6335), § burning ground (lines 6380-6381), § skill damage over time (lines 6454-6466)
// @ 868135ae

use tc_core::calc::damage::{DamageType, DamageTypeMap};
use tc_core::model::{ModKind, ModName, VarId};
use tc_data::GameData;

use crate::offence::hit_damage::stats::type_stats;
use crate::offence::mods::Mods;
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
    chance: Option<FlatChance>,
}

#[derive(Debug)]
struct FlatChance {
    base: [ModName; 2],
    overridden: [ModName; 1],
    critical_strike: VarId,
}

impl FlatChance {
    fn any(&self, ctx: &mut StageCtx<'_>, at: &OffenceAt, skill: Mods) -> Result<bool, CalcError> {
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
            if skill.sum(ctx, ModKind::Base, given, &self.base)? > 0.0
                || (skill.override_value(ctx, given, &self.overridden)?).is_some()
            {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

type DotKeys = [Box<str>; 2];

/// `fulldps.dot_sources`, run after each Full DPS round's offence for the round's skill.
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
                DamagingAilment {
                    scales_from: &ailment.scales_from,
                    cannot: [ModName::from_pob(&format!("Cannot{name}"))],
                    chance: FLAT_CHANCE.contains(&name).then(|| FlatChance {
                        base: [
                            ModName::from_pob(&format!("{name}Chance")),
                            ModName::from_pob("AilmentChance"),
                        ],
                        overridden: [ModName::from_pob(&format!("{name}Chance"))],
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
    ctx.charge_iter(ailment.scales_from.len())?;
    let mut damage = false;
    for &kind in ailment.scales_from {
        let stats = type_stats(kind);
        for stat in [stats.stored_hit.max, stats.stored_crit.max] {
            damage |= ctx.pass_stat(at, stat)?.is_some_and(|value| value > 0.0);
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
