//! What a pass inflicts an ailment from: the damage types that can inflict it and their hit
//! damage before mitigation.

// Behaviour reference: Modules/CalcOffence.lua calcs.offence § canDoAilment (lines 5348-5366),
// calcAverageUnmitigatedSourceDamage (lines 5368-5383), calcMinMaxUnmitigatedAilmentSourceDamage
// (lines 5390-5416), calcMinMaxPoiseSourceDamage (lines 5418-5452) @ 868135ae

use tc_core::calc::ailment::{SourceDamage, SourceRange};
use tc_core::calc::damage::{DamageType, DamageTypeMap};
use tc_core::calc::hit_damage::DamageRange;
use tc_core::model::{ModName, ModValue};
use tc_core::stats::HandStat;

use super::one;
use crate::stages::offence::hit_damage::stats::type_stats;
use crate::stages::offence::mods::{Mods, lua_number};
use crate::{CalcError, CfgSel, OffenceAt, StageCtx, StageId};

/// The names one damage type of one ailment reads.
#[derive(Debug)]
struct TypeNames {
    deal_no: [ModName; 2],
    cannot: [ModName; 2],
    can: [ModName; 2],
    hit_override: [ModName; 1],
    crit_override: [ModName; 1],
    buildup: [ModName; 1],
    range: Option<[HandStat; 2]>,
}

/// An ailment's sources: the damage types it scales from without a mod letting it, and the names
/// each type reads.
#[derive(Debug)]
pub(super) struct AilmentSource {
    scales_from: DamageTypeMap<bool>,
    types: DamageTypeMap<TypeNames>,
    never_from_crit: [ModName; 1],
    mitigated: bool,
}

impl AilmentSource {
    /// The sources of the ailment PoB names `ailment`, which scales from the types
    /// `scales_from` holds.
    pub(super) fn new(ailment: &str, scales_from: DamageTypeMap<bool>) -> Self {
        let pair =
            |first: String, second: String| [ModName::from_pob(&first), ModName::from_pob(&second)];
        Self {
            scales_from,
            types: DamageTypeMap::from_fn(|kind| TypeNames {
                deal_no: pair(format!("DealNo{kind}"), "DealNoDamage".to_owned()),
                cannot: pair(format!("{kind}Cannot{ailment}"), format!("Cannot{ailment}")),
                can: pair(format!("{kind}Can{ailment}"), format!("Can{ailment}")),
                hit_override: one(&format!("{ailment}{kind}HitDamage")),
                crit_override: one(&format!("{ailment}{kind}CritDamage")),
                buildup: one(&format!("{kind}{ailment}Buildup")),
                range: HandStat::from_pob(&format!("{ailment}{kind}Min"))
                    .zip(HandStat::from_pob(&format!("{ailment}{kind}Max")))
                    .map(|(min, max)| [min, max]),
            }),
            never_from_crit: one("AilmentsAreNeverFromCrit"),
            mitigated: false,
        }
    }

    /// The sources with each type's hit damage after the enemy's mitigation of it, its
    /// `<Type>EffMult`, as shock's chance reads them.
    pub(super) const fn after_mitigation(mut self) -> Self {
        self.mitigated = true;
        self
    }

    /// Whether hits of `kind` can inflict the ailment in the pass `at`: the skill can deal the
    /// type, and the ailment scales from it and is not prevented, or a mod lets the type
    /// inflict it.
    pub(super) fn can_inflict(
        &self,
        ctx: &mut StageCtx<'_>,
        at: &OffenceAt,
        kind: DamageType,
    ) -> Result<bool, CalcError> {
        let mods = Mods::skill(ctx, &at.skill)?;
        let names = &self.types[kind];
        if mods.flag(ctx, CfgSel::Skill(&at.skill), &names.deal_no)? {
            return Ok(false);
        }
        if self.scales_from[kind] {
            return Ok(!mods.flag(ctx, at.cfg(), &names.cannot)?);
        }
        mods.flag(ctx, at.cfg(), &names.can)
    }

    /// The non-crit and crit ranges the ailment scales from in the pass `at`, before the enemy
    /// mitigates them, writing each inflicting type's non-crit range to its
    /// `<Ailment><Type>Min` and `Max` where the outputs declare them.
    pub(super) fn range(
        &self,
        ctx: &mut StageCtx<'_>,
        at: &OffenceAt,
    ) -> Result<SourceRange, CalcError> {
        let mods = Mods::skill(ctx, &at.skill)?;
        let can_crit = !mods.flag(ctx, at.cfg(), &self.never_from_crit)?;
        let stage = ctx.stage_id();
        let mut hit = DamageRange { min: 0.0, max: 0.0 };
        let mut crit = DamageRange { min: 0.0, max: 0.0 };
        for kind in DamageType::ALL {
            if !self.can_inflict(ctx, at, kind)? {
                continue;
            }
            let names = &self.types[kind];
            let stored = type_stats(kind);
            let hit_override = number(
                stage,
                mods.override_value(ctx, at.cfg(), &names.hit_override)?,
            )?;
            let mitigation = if self.mitigated {
                ctx.pass_stat(at, stored.eff_mult)?.unwrap_or(1.0)
            } else {
                1.0
            };
            let more = mods.more(ctx, at.cfg(), &names.buildup)? * mitigation;
            let hit_min = stored_or(ctx, at, hit_override, stored.stored_hit.min)?;
            let hit_max = stored_or(ctx, at, hit_override, stored.stored_hit.max)?;
            hit.min += hit_min * more;
            hit.max += hit_max * more;
            if let Some([min, max]) = names.range {
                ctx.set_pass_stat(at, min, hit_min * more)?;
                ctx.set_pass_stat(at, max, hit_max * more)?;
            }
            if can_crit {
                let crit_override = number(
                    stage,
                    mods.override_value(ctx, at.cfg(), &names.crit_override)?,
                )?;
                let crit_min = stored_or(ctx, at, crit_override, stored.stored_crit.min)?;
                let crit_max = stored_or(ctx, at, crit_override, stored.stored_crit.max)?;
                crit.min += crit_min * more;
                crit.max += crit_max * more;
            }
        }
        Ok(SourceRange { hit, crit })
    }

    /// The average non-crit and crit hit damage the ailment is inflicted from in the pass `at`,
    /// before the enemy mitigates it.
    pub(super) fn average(
        &self,
        ctx: &mut StageCtx<'_>,
        at: &OffenceAt,
    ) -> Result<SourceDamage, CalcError> {
        let mods = Mods::skill(ctx, &at.skill)?;
        let can_crit = !mods.flag(ctx, at.cfg(), &self.never_from_crit)?;
        let mut source = SourceDamage::default();
        for kind in DamageType::ALL {
            if !self.can_inflict(ctx, at, kind)? {
                continue;
            }
            let stored = type_stats(kind);
            source.hit += required(ctx, at, stored.hit.average)?;
            if can_crit {
                source.crit += required(ctx, at, stored.crit.average)?;
            }
        }
        Ok(source)
    }

    /// The average hit damage a buildup scales from in the pass `at`, non-crits and crits
    /// weighted by the pass's crit chance unless ailments are never from crits, writing each
    /// inflicting type's non-crit minimum and average to its `stats`.
    pub(super) fn poise(
        &self,
        ctx: &mut StageCtx<'_>,
        at: &OffenceAt,
        stats: impl Fn(DamageType) -> Option<[HandStat; 2]>,
    ) -> Result<f64, CalcError> {
        let mods = Mods::skill(ctx, &at.skill)?;
        let can_crit = !mods.flag(ctx, at.cfg(), &self.never_from_crit)?;
        let stage = ctx.stage_id();
        let mut source = SourceDamage::default();
        for kind in DamageType::ALL {
            if !self.can_inflict(ctx, at, kind)? {
                continue;
            }
            let names = &self.types[kind];
            let stored = type_stats(kind);
            let hit_override = number(
                stage,
                mods.override_value(ctx, at.cfg(), &names.hit_override)?,
            )?;
            let more = mods.more(ctx, at.cfg(), &names.buildup)?;
            let min = stored_or(ctx, at, hit_override, stored.stored_hit.min)?;
            let average = stored_or(ctx, at, hit_override, stored.hit.average)?;
            if let Some([min_stat, average_stat]) = stats(kind) {
                ctx.set_pass_stat(at, min_stat, min * more)?;
                ctx.set_pass_stat(at, average_stat, average * more)?;
            }
            source.hit += average * more;
            if can_crit {
                let crit_override = number(
                    stage,
                    mods.override_value(ctx, at.cfg(), &names.crit_override)?,
                )?;
                source.crit += stored_or(ctx, at, crit_override, stored.crit.average)? * more;
            }
        }
        if !can_crit {
            return Ok(source.hit);
        }
        Ok(source.crit_weighted(required(ctx, at, HandStat::CritChance)?))
    }
}

/// A number of the pass output PoB does arithmetic on.
fn required(ctx: &StageCtx<'_>, at: &OffenceAt, stat: HandStat) -> Result<f64, CalcError> {
    ctx.pass_stat(at, stat)?.ok_or(CalcError::NotANumber {
        stage: ctx.stage_id(),
        stat: stat.pob_name(),
    })
}

/// The override, else the stored damage `stat`, else 0.
fn stored_or(
    ctx: &StageCtx<'_>,
    at: &OffenceAt,
    value: Option<f64>,
    stat: HandStat,
) -> Result<f64, CalcError> {
    match value {
        Some(value) => Ok(value),
        None => Ok(ctx.pass_stat(at, stat)?.unwrap_or(0.0)),
    }
}

/// An override PoB does arithmetic on.
fn number(stage: StageId, value: Option<ModValue>) -> Result<Option<f64>, CalcError> {
    value
        .map(|value| {
            lua_number(&value).ok_or(CalcError::NotANumber {
                stage,
                stat: "ailment source damage override",
            })
        })
        .transpose()
}
