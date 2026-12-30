// Behaviour reference: CalcPerform.lua doActorCharges (lines 1072-1228) @ 868135ae

use tc_core::calc::pob_math::lua;
use tc_core::model::{ModKind, ModName, VarId};
use tc_moddb::QueryCfg;

use super::db::Db;
use super::unmodelled;
use crate::party;
use crate::stages::setup::new_mod::NewMod;
use crate::{
    ActorRef, CalcError, DiagnosticKind, InvocationId, OutFamily, OutStat, Stage, StageCtx, StageId,
};

const ID: StageId = StageId::new("perform.charges");

const READS: [&str; 49] = [
    "PowerChargesMin",
    "PowerChargesMax",
    "PowerChargesDuration",
    "PowerCharges",
    "MinimumPowerChargesIsMaximumPowerCharges",
    "HaveMaximumPowerCharges",
    "FrenzyChargesMin",
    "FrenzyChargesMax",
    "FrenzyChargesDuration",
    "FrenzyCharges",
    "MinimumFrenzyChargesIsMaximumFrenzyCharges",
    "HaveMaximumFrenzyCharges",
    "EnduranceChargesMin",
    "EnduranceChargesMax",
    "EnduranceChargesDuration",
    "EnduranceCharges",
    "MinimumEnduranceChargesIsMaximumEnduranceCharges",
    "HaveMaximumEnduranceCharges",
    "ChargeDuration",
    "MaximumFrenzyChargesIsMaximumPowerCharges",
    "MaximumEnduranceChargesIsMaximumFrenzyCharges",
    "PowerChargesConvertToAbsorptionCharges",
    "MinimumPowerChargesEqualsMinimumAbsorptionCharges",
    "MaximumPowerChargesEqualsMaximumAbsorptionCharges",
    "FrenzyChargesConvertToAfflictionCharges",
    "MinimumFrenzyChargesEqualsMinimumAfflictionCharges",
    "MaximumFrenzyChargesEqualsMaximumAfflictionCharges",
    "EnduranceChargesConvertToBrutalCharges",
    "MinimumEnduranceChargesEqualsMinimumBrutalCharges",
    "MaximumEnduranceChargesEqualsMaximumBrutalCharges",
    "SiphoningChargesMax",
    "ChallengerChargesMax",
    "BlitzChargesMax",
    "InspirationChargesMax",
    "CrabBarriersMax",
    "BloodChargesMax",
    "SpiritChargesMax",
    "UseSiphoningCharges",
    "UseChallengerCharges",
    "UseBlitzCharges",
    "UseGhostShrouds",
    "SiphoningCharges",
    "ChallengerCharges",
    "BlitzCharges",
    "InspirationCharges",
    "GhostShrouds",
    "BloodCharges",
    "SpiritCharges",
    "CrabBarriers",
];

/// The charge stage, `perform.charges`.
#[derive(Clone, Copy, Debug, Default)]
pub struct Charges;

impl Charges {
    /// The stage.
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}

impl Stage for Charges {
    fn id(&self) -> StageId {
        ID
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[OutFamily::Charges]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let db = Db::of(ctx, invocation)?;
        unmodelled::report_reads(ctx, db, &READS)?;
        let limits = main_limits(ctx, db)?;
        let others = other_maxima(ctx, db, &limits)?;
        for stat in INITIAL_ZEROS {
            ctx.set_stat(db.actor, stat, 0.0)?;
        }
        let limits = minimum_is_maximum(ctx, db, limits)?;
        let mut current = [0.0; 3];
        let mut removable = [0.0; 3];
        for (((kind, limits), current), removable) in MAIN
            .iter()
            .zip(limits)
            .zip(&mut current)
            .zip(&mut removable)
        {
            (*current, *removable) = current_charges(ctx, db, kind, limits)?;
        }
        let others = other_charges(ctx, db, &others)?;
        for ((kind, limits), current) in MAIN.iter().zip(limits).zip(&mut current) {
            if db.flag(ctx, kind.have_maximum)? {
                *current = limits.max;
                ctx.set_stat(db.actor, kind.charges, limits.max)?;
            }
        }
        let [power, frenzy, endurance] = current;
        let [power_limits, ..] = limits;
        let [removable_power, removable_frenzy, removable_endurance] = removable;
        let total = power + frenzy + endurance;
        let removable_total = removable_endurance + removable_frenzy + removable_power;
        ctx.set_stat(db.actor, OutStat::TotalCharges, total)?;
        ctx.set_stat(db.actor, OutStat::RemovableTotalCharges, removable_total)?;
        let multipliers = [
            ("PowerCharge", power),
            ("PowerChargeMax", power_limits.max),
            ("RemovablePowerCharge", removable_power),
            ("FrenzyCharge", frenzy),
            ("RemovableFrenzyCharge", removable_frenzy),
            ("EnduranceCharge", endurance),
            ("RemovableEnduranceCharge", removable_endurance),
            ("TotalCharges", total),
            ("RemovableTotalCharges", removable_total),
        ];
        for (var, value) in multipliers.into_iter().chain(others) {
            ctx.set_multiplier(db.actor, VarId::from_pob(var), value)?;
        }
        Ok(())
    }
}

struct MainKind {
    min: OutStat,
    max: OutStat,
    duration: OutStat,
    charges: OutStat,
    removable: OutStat,
    minimum_is_maximum: &'static str,
    used: &'static str,
    have_maximum: &'static str,
    extra_consumable: Option<&'static str>,
    alternate: Alternate,
}

struct Alternate {
    min: OutStat,
    max: OutStat,
    charges: OutStat,
    convert: &'static str,
    min_equals: &'static str,
    max_equals: &'static str,
}

const POWER: MainKind = MainKind {
    min: OutStat::PowerChargesMin,
    max: OutStat::PowerChargesMax,
    duration: OutStat::PowerChargesDuration,
    charges: OutStat::PowerCharges,
    removable: OutStat::RemovablePowerCharges,
    minimum_is_maximum: "MinimumPowerChargesIsMaximumPowerCharges",
    used: "Condition:UsePowerCharges",
    have_maximum: "HaveMaximumPowerCharges",
    extra_consumable: Some("Multiplier:ExtraConsumablePowerCharges"),
    alternate: Alternate {
        min: OutStat::AbsorptionChargesMin,
        max: OutStat::AbsorptionChargesMax,
        charges: OutStat::AbsorptionCharges,
        convert: "PowerChargesConvertToAbsorptionCharges",
        min_equals: "MinimumPowerChargesEqualsMinimumAbsorptionCharges",
        max_equals: "MaximumPowerChargesEqualsMaximumAbsorptionCharges",
    },
};

const FRENZY: MainKind = MainKind {
    min: OutStat::FrenzyChargesMin,
    max: OutStat::FrenzyChargesMax,
    duration: OutStat::FrenzyChargesDuration,
    charges: OutStat::FrenzyCharges,
    removable: OutStat::RemovableFrenzyCharges,
    minimum_is_maximum: "MinimumFrenzyChargesIsMaximumFrenzyCharges",
    used: "Condition:UseFrenzyCharges",
    have_maximum: "HaveMaximumFrenzyCharges",
    extra_consumable: None,
    alternate: Alternate {
        min: OutStat::AfflictionChargesMin,
        max: OutStat::AfflictionChargesMax,
        charges: OutStat::AfflictionCharges,
        convert: "FrenzyChargesConvertToAfflictionCharges",
        min_equals: "MinimumFrenzyChargesEqualsMinimumAfflictionCharges",
        max_equals: "MaximumFrenzyChargesEqualsMaximumAfflictionCharges",
    },
};

const ENDURANCE: MainKind = MainKind {
    min: OutStat::EnduranceChargesMin,
    max: OutStat::EnduranceChargesMax,
    duration: OutStat::EnduranceChargesDuration,
    charges: OutStat::EnduranceCharges,
    removable: OutStat::RemovableEnduranceCharges,
    minimum_is_maximum: "MinimumEnduranceChargesIsMaximumEnduranceCharges",
    used: "Condition:UseEnduranceCharges",
    have_maximum: "HaveMaximumEnduranceCharges",
    extra_consumable: None,
    alternate: Alternate {
        min: OutStat::BrutalChargesMin,
        max: OutStat::BrutalChargesMax,
        charges: OutStat::BrutalCharges,
        convert: "EnduranceChargesConvertToBrutalCharges",
        min_equals: "MinimumEnduranceChargesEqualsMinimumBrutalCharges",
        max_equals: "MaximumEnduranceChargesEqualsMaximumBrutalCharges",
    },
};

const MAIN: [&MainKind; 3] = [&POWER, &FRENZY, &ENDURANCE];

const INITIAL_ZEROS: [OutStat; 13] = [
    OutStat::PowerCharges,
    OutStat::FrenzyCharges,
    OutStat::EnduranceCharges,
    OutStat::SiphoningCharges,
    OutStat::ChallengerCharges,
    OutStat::BlitzCharges,
    OutStat::InspirationCharges,
    OutStat::GhostShrouds,
    OutStat::BrutalCharges,
    OutStat::AbsorptionCharges,
    OutStat::AfflictionCharges,
    OutStat::BloodCharges,
    OutStat::SpiritCharges,
];

#[derive(Clone, Copy, Debug, PartialEq)]
struct Limits {
    min: f64,
    max: f64,
}

fn main_limits(ctx: &mut StageCtx<'_>, db: Db) -> Result<[Limits; 3], CalcError> {
    let power = limits(ctx, db, &POWER, |ctx| {
        let sum = db.sum(ctx, ModKind::Base, POWER.max.pob_name())?;
        Ok(db
            .override_output(ctx, POWER.max.pob_name())?
            .unwrap_or_else(|| lua::max(sum, 0.0)))
    })?;
    let frenzy_is_power = "MaximumFrenzyChargesIsMaximumPowerCharges";
    link_maximum(ctx, db, frenzy_is_power, FRENZY.max, power.max)?;
    let frenzy = limits(ctx, db, &FRENZY, |ctx| {
        if let Some(max) = db.override_output(ctx, FRENZY.max.pob_name())? {
            return Ok(max);
        }
        let max = if db.flag(ctx, frenzy_is_power)? {
            power.max
        } else {
            db.sum(ctx, ModKind::Base, FRENZY.max.pob_name())?
        };
        Ok(lua::max(max, 0.0))
    })?;
    let endurance_is_frenzy = "MaximumEnduranceChargesIsMaximumFrenzyCharges";
    link_maximum(ctx, db, endurance_is_frenzy, ENDURANCE.max, frenzy.max)?;
    let endurance = limits(ctx, db, &ENDURANCE, |ctx| {
        let max = match db.override_number(ctx, ENDURANCE.max.pob_name())? {
            Some(max) => max,
            None => match party_endurance_max(ctx)? {
                Some(max) => max,
                None if db.flag(ctx, endurance_is_frenzy)? => frenzy.max,
                None => db.sum(ctx, ModKind::Base, ENDURANCE.max.pob_name())?,
            },
        };
        Ok(lua::max(max, 0.0))
    })?;
    Ok([power, frenzy, endurance])
}

/// The party's `EnduranceChargesMax` under its `PartyMemberMaximumEnduranceChargesEqualToYours`.
fn party_endurance_max(ctx: &mut StageCtx<'_>) -> Result<Option<f64>, CalcError> {
    if !party::member_flag(ctx, "PartyMemberMaximumEnduranceChargesEqualToYours") {
        return Ok(None);
    }
    party::member_number(ctx, ENDURANCE.max.pob_name())
}

fn limits(
    ctx: &mut StageCtx<'_>,
    db: Db,
    kind: &MainKind,
    max: impl FnOnce(&mut StageCtx<'_>) -> Result<f64, CalcError>,
) -> Result<Limits, CalcError> {
    let min = lua::max(db.sum(ctx, ModKind::Base, kind.min.pob_name())?, 0.0);
    ctx.set_stat(db.actor, kind.min, min)?;
    let max = max(ctx)?;
    ctx.set_stat(db.actor, kind.max, max)?;
    let base = db.sum(ctx, ModKind::Base, "ChargeDuration")?;
    let names = [
        ModName::from_pob(kind.duration.pob_name()),
        ModName::from_pob("ChargeDuration"),
    ];
    let duration = lua::floor(db.scaler_names(ctx, &names)?.apply(base));
    ctx.set_stat(db.actor, kind.duration, duration)?;
    Ok(Limits { min, max })
}

fn link_maximum(
    ctx: &mut StageCtx<'_>,
    db: Db,
    flag: &str,
    max: OutStat,
    value: f64,
) -> Result<(), CalcError> {
    if !db.flag(ctx, flag)? {
        return Ok(());
    }
    let source = db.first_mod_source(ctx, flag)?;
    let mut cfg = QueryCfg::default();
    cfg.source = source
        .as_ref()
        .and_then(|source| source.category())
        .map(str::to_owned);
    if db.has_mod_cfg(ctx, ModKind::Override, &cfg, max.pob_name())? {
        return Ok(());
    }
    let mut modifier = NewMod::new(max.pob_name(), ModKind::Override, value).build();
    modifier.source = source;
    ctx.add_mod(db.actor, modifier)
}

fn other_maxima(
    ctx: &mut StageCtx<'_>,
    db: Db,
    limits: &[Limits; 3],
) -> Result<[f64; 7], CalcError> {
    let max = |ctx: &mut StageCtx<'_>, stat: OutStat| {
        let max = lua::max(db.sum(ctx, ModKind::Base, stat.pob_name())?, 0.0);
        ctx.set_stat(db.actor, stat, max).map(|()| max)
    };
    let siphoning = max(ctx, OutStat::SiphoningChargesMax)?;
    let challenger = max(ctx, OutStat::ChallengerChargesMax)?;
    let blitz = max(ctx, OutStat::BlitzChargesMax)?;
    let inspiration = max(ctx, OutStat::InspirationChargesMax)?;
    let crab = max(ctx, OutStat::CrabBarriersMax)?;
    let [power, frenzy, endurance] = limits;
    for (kind, limits) in [(&ENDURANCE, endurance), (&POWER, power), (&FRENZY, frenzy)] {
        alternate_limits(ctx, db, kind, *limits)?;
    }
    let blood = max(ctx, OutStat::BloodChargesMax)?;
    let spirit = max(ctx, OutStat::SpiritChargesMax)?;
    Ok([
        siphoning,
        challenger,
        blitz,
        inspiration,
        crab,
        blood,
        spirit,
    ])
}

fn alternate_limits(
    ctx: &mut StageCtx<'_>,
    db: Db,
    kind: &MainKind,
    limits: Limits,
) -> Result<(), CalcError> {
    let alternate = &kind.alternate;
    let min = if !db.flag(ctx, alternate.min_equals)? {
        0.0
    } else if db.flag(ctx, kind.minimum_is_maximum)? {
        limits.max
    } else {
        limits.min
    };
    ctx.set_stat(db.actor, alternate.min, lua::max(min, 0.0))?;
    let max = if db.flag(ctx, alternate.max_equals)? {
        limits.max
    } else {
        0.0
    };
    ctx.set_stat(db.actor, alternate.max, lua::max(max, 0.0))
}

fn minimum_is_maximum(
    ctx: &mut StageCtx<'_>,
    db: Db,
    limits: [Limits; 3],
) -> Result<[Limits; 3], CalcError> {
    let [mut power, mut frenzy, mut endurance] = limits;
    for (kind, limits) in [
        (&FRENZY, &mut frenzy),
        (&ENDURANCE, &mut endurance),
        (&POWER, &mut power),
    ] {
        if db.flag(ctx, kind.minimum_is_maximum)? {
            limits.min = limits.max;
            ctx.set_stat(db.actor, kind.min, limits.max)?;
        }
    }
    Ok([power, frenzy, endurance])
}

fn current_charges(
    ctx: &mut StageCtx<'_>,
    db: Db,
    kind: &MainKind,
    limits: Limits,
) -> Result<(f64, f64), CalcError> {
    let mut charges = 0.0;
    if db.flag(ctx, kind.used)? {
        charges = db
            .override_number(ctx, kind.charges.pob_name())?
            .unwrap_or(limits.max);
        ctx.set_stat(db.actor, kind.charges, charges)?;
    }
    let alternate = &kind.alternate;
    if db.flag(ctx, alternate.convert)? {
        let stats = ctx.state().stats(db.actor)?;
        let alternate_min = stats.get(alternate.min).unwrap_or(0.0);
        let alternate_max = stats.get(alternate.max).unwrap_or(0.0);
        let converted = lua::max(charges, lua::min(alternate_max, alternate_min));
        ctx.set_stat(db.actor, alternate.charges, converted)?;
        charges = 0.0;
    } else {
        charges = lua::max(charges, lua::min(limits.max, limits.min));
    }
    ctx.set_stat(db.actor, kind.charges, charges)?;
    let removable = lua::max(charges - limits.min, 0.0);
    let extra = match kind.extra_consumable {
        Some(name) if removable > 0.0 => extra_consumable(ctx, db, name)?,
        _ => 0.0,
    };
    let removable = removable + extra;
    ctx.set_stat(db.actor, kind.removable, removable)?;
    Ok((charges, removable))
}

fn extra_consumable(ctx: &mut StageCtx<'_>, db: Db, name: &str) -> Result<f64, CalcError> {
    if !db.has_mod(ctx, ModKind::Base, name)? {
        return Ok(0.0);
    }
    let mechanic = "perform.main_skill_conditions";
    ctx.diagnose(DiagnosticKind::Unsupported { mechanic })?;
    db.sum(ctx, ModKind::Base, name)
}

fn other_charges(
    ctx: &mut StageCtx<'_>,
    db: Db,
    maxima: &[f64; 7],
) -> Result<[(&'static str, f64); 11], CalcError> {
    let [
        siphoning,
        challenger,
        blitz,
        inspiration,
        crab,
        blood,
        spirit,
    ] = *maxima;
    let siphoning = used(
        ctx,
        db,
        "UseSiphoningCharges",
        OutStat::SiphoningCharges,
        siphoning,
    )?;
    let challenger = used(
        ctx,
        db,
        "UseChallengerCharges",
        OutStat::ChallengerCharges,
        challenger,
    )?;
    let blitz = used(ctx, db, "UseBlitzCharges", OutStat::BlitzCharges, blitz)?;
    let inspiration = if db.actor == ActorRef::Player {
        let stat = OutStat::InspirationCharges;
        let value = override_or(ctx, db, stat, inspiration)?;
        ctx.set_stat(db.actor, stat, value).map(|()| value)?
    } else {
        0.0
    };
    let shrouds = used(ctx, db, "UseGhostShrouds", OutStat::GhostShrouds, 3.0)?;
    let blood = capped(ctx, db, OutStat::BloodCharges, blood, blood)?;
    let spirit = capped(ctx, db, OutStat::SpiritCharges, 0.0, spirit)?;
    let crab = capped(ctx, db, OutStat::CrabBarriers, crab, crab)?;
    let stats = ctx.state().stats(db.actor)?;
    let written = |stat: OutStat| stats.get(stat).unwrap_or(0.0);
    Ok([
        ("SiphoningCharge", siphoning),
        ("ChallengerCharge", challenger),
        ("BlitzCharge", blitz),
        ("InspirationCharge", inspiration),
        ("GhostShroud", shrouds),
        ("CrabBarrier", crab),
        ("BrutalCharge", written(OutStat::BrutalCharges)),
        ("AbsorptionCharge", written(OutStat::AbsorptionCharges)),
        ("AfflictionCharge", written(OutStat::AfflictionCharges)),
        ("BloodCharge", blood),
        ("SpiritCharge", spirit),
    ])
}

fn used(
    ctx: &mut StageCtx<'_>,
    db: Db,
    flag: &str,
    stat: OutStat,
    default: f64,
) -> Result<f64, CalcError> {
    if !db.flag(ctx, flag)? {
        return Ok(0.0);
    }
    let value = override_or(ctx, db, stat, default)?;
    ctx.set_stat(db.actor, stat, value).map(|()| value)
}

fn capped(
    ctx: &mut StageCtx<'_>,
    db: Db,
    stat: OutStat,
    default: f64,
    max: f64,
) -> Result<f64, CalcError> {
    let value = db.override_number(ctx, stat.pob_name())?.unwrap_or(default);
    let value = lua::min(value, max);
    ctx.set_stat(db.actor, stat, value).map(|()| value)
}

fn override_or(
    ctx: &mut StageCtx<'_>,
    db: Db,
    stat: OutStat,
    default: f64,
) -> Result<f64, CalcError> {
    Ok(db.override_output(ctx, stat.pob_name())?.unwrap_or(default))
}
