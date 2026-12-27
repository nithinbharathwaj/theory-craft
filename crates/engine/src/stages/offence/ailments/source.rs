//! What a pass inflicts an ailment from: the damage types that can inflict it and their hit
//! damage before mitigation.

// Behaviour reference: Modules/CalcOffence.lua calcs.offence § canDoAilment (lines 5348-5366),
// calcMinMaxUnmitigatedAilmentSourceDamage (lines 5390-5416) @ 868135ae

use tc_core::calc::ailment::SourceRange;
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
}

impl AilmentSource {
    /// The sources of the ailment PoB names `ailment`, which scales from the types
    /// `scales_from` accepts.
    pub(super) fn new(ailment: &str, scales_from: impl Fn(DamageType) -> bool) -> Self {
        let pair =
            |first: String, second: String| [ModName::from_pob(&first), ModName::from_pob(&second)];
        Self {
            scales_from: DamageTypeMap::from_fn(scales_from),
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
        }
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
            let more = mods.more(ctx, at.cfg(), &names.buildup)?;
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
