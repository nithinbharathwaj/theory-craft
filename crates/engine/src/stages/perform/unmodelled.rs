//! The conditions, multipliers and outputs PoB sets between the attributes and `calcs.defence`,
//! which the engine does not model yet, and the scan that reports a defence stage's mods reading them
//! (design note 0004 §6).

// Behaviour reference: CalcPerform.lua doActorMisc (lines 584-861), doActorCharges
// (lines 862-1016), calcs.perform § buffs, auras, curses and enemy ailments (lines 1863-3451)
// @ 0ed218c5

use std::slice;

use tc_core::budget::Counter;
use tc_core::model::{
    Amount, ModName, ModValue, Modifier, OneOrList, OutputName, StatAmount, TagKind, VarId,
};

use super::db::Db;
use crate::{CalcError, DiagnosticKind, StageCtx};

/// The `Unsupported` mechanic a read of an unmodelled variable reports.
const MECHANIC: &str = "perform.charges_misc_buffs";

/// How a rule names variables: one name, or every name with a prefix or a suffix, for the names
/// PoB builds from a buff's, aura's or curse's name.
#[derive(Clone, Copy, Debug)]
enum Rule {
    Exact(&'static str),
    Prefix(&'static str),
    Suffix(&'static str),
}

impl Rule {
    fn matches(self, var: &str) -> bool {
        match self {
            Self::Exact(name) => var == name,
            Self::Prefix(prefix) => var.starts_with(prefix),
            Self::Suffix(suffix) => var.ends_with(suffix),
        }
    }
}

/// The conditions those steps set, on the actor or its enemy.
const CONDITIONS: [Rule; 18] = [
    Rule::Exact("Fortified"),
    Rule::Exact("HaveMaximumFortification"),
    Rule::Exact("HerEmbrace"),
    Rule::Exact("Elusive"),
    Rule::Exact("CanWither"),
    Rule::Exact("Leeching"),
    Rule::Exact("LeechingLife"),
    Rule::Exact("LeechingEnergyShield"),
    Rule::Exact("HaveMaximumRage"),
    Rule::Exact("Slowed"),
    Rule::Exact("Cursed"),
    Rule::Exact("Marked"),
    Rule::Exact("Chilled"),
    Rule::Exact("Shocked"),
    Rule::Exact("AlreadyChilled"),
    Rule::Exact("AlreadyShocked"),
    Rule::Prefix("AffectedBy"),
    Rule::Prefix("SelfCast"),
];

/// The multipliers those steps set, on the actor or its enemy.
const MULTIPLIERS: [Rule; 41] = [
    Rule::Exact("Cruelty"),
    Rule::Exact("Rage"),
    Rule::Exact("RageEffect"),
    Rule::Exact("BuffOnSelf"),
    Rule::Exact("UnholyMightMagnitude"),
    Rule::Exact("ManaBurnStacks"),
    Rule::Exact("WeepingWoundsStacks"),
    Rule::Exact("EffectiveManaBurnStacks"),
    Rule::Exact("SoulEater"),
    Rule::Exact("PowerCharge"),
    Rule::Exact("PowerChargeMax"),
    Rule::Exact("RemovablePowerCharge"),
    Rule::Exact("FrenzyCharge"),
    Rule::Exact("RemovableFrenzyCharge"),
    Rule::Exact("EnduranceCharge"),
    Rule::Exact("RemovableEnduranceCharge"),
    Rule::Exact("TotalCharges"),
    Rule::Exact("RemovableTotalCharges"),
    Rule::Exact("SiphoningCharge"),
    Rule::Exact("ChallengerCharge"),
    Rule::Exact("BlitzCharge"),
    Rule::Exact("InspirationCharge"),
    Rule::Exact("GhostShroud"),
    Rule::Exact("CrabBarrier"),
    Rule::Exact("BrutalCharge"),
    Rule::Exact("AbsorptionCharge"),
    Rule::Exact("AfflictionCharge"),
    Rule::Exact("BloodCharge"),
    Rule::Exact("SpiritCharge"),
    Rule::Exact("Herald"),
    Rule::Exact("AuraAffectingSelf"),
    Rule::Exact("EmpoweringWarcryCount"),
    Rule::Exact("CurseOnSelf"),
    Rule::Exact("CurseOnEnemy"),
    Rule::Exact("ImpaleStacks"),
    Rule::Exact("ChillEffect"),
    Rule::Exact("ShockEffect"),
    Rule::Exact("100msEarthquakeDuration"),
    Rule::Suffix("Stack"),
    Rule::Suffix("MaxStages"),
    Rule::Suffix("StageAfterFirst"),
];

/// The outputs those steps write, which `PerStat`, `PercentStat` and `StatThreshold` tags read
/// through `GetStat`: `doActorCharges`' and `doActorMisc`'s, the enemy's curse and mark limits,
/// the chill and shock values, and the attribute requirements (`Req<attr>…`,
/// `<attr>RequirementsOn<slot>`).
const OUTPUTS: [Rule; 62] = [
    Rule::Exact("AbsorptionCharges"),
    Rule::Exact("AbsorptionChargesMax"),
    Rule::Exact("AbsorptionChargesMin"),
    Rule::Exact("AfflictionCharges"),
    Rule::Exact("AfflictionChargesMax"),
    Rule::Exact("AfflictionChargesMin"),
    Rule::Exact("BlitzCharges"),
    Rule::Exact("BlitzChargesMax"),
    Rule::Exact("BloodCharges"),
    Rule::Exact("BloodChargesMax"),
    Rule::Exact("BrutalCharges"),
    Rule::Exact("BrutalChargesMax"),
    Rule::Exact("BrutalChargesMin"),
    Rule::Exact("ChallengerCharges"),
    Rule::Exact("ChallengerChargesMax"),
    Rule::Exact("CrabBarriers"),
    Rule::Exact("CrabBarriersMax"),
    Rule::Exact("ElusiveEffectMod"),
    Rule::Exact("EnduranceCharges"),
    Rule::Exact("EnduranceChargesDuration"),
    Rule::Exact("EnduranceChargesMax"),
    Rule::Exact("EnduranceChargesMin"),
    Rule::Exact("FortificationStacks"),
    Rule::Exact("FrenzyCharges"),
    Rule::Exact("FrenzyChargesDuration"),
    Rule::Exact("FrenzyChargesMax"),
    Rule::Exact("FrenzyChargesMin"),
    Rule::Exact("GhostShrouds"),
    Rule::Exact("InherentRageLoss"),
    Rule::Exact("InherentRageLossDelay"),
    Rule::Exact("InspirationCharges"),
    Rule::Exact("InspirationChargesMax"),
    Rule::Exact("MaximumRage"),
    Rule::Exact("PowerCharges"),
    Rule::Exact("PowerChargesDuration"),
    Rule::Exact("PowerChargesMax"),
    Rule::Exact("PowerChargesMin"),
    Rule::Exact("Rage"),
    Rule::Exact("RageEffect"),
    Rule::Exact("RemovableEnduranceCharges"),
    Rule::Exact("RemovableFrenzyCharges"),
    Rule::Exact("RemovablePowerCharges"),
    Rule::Exact("RemovableTotalCharges"),
    Rule::Exact("SiphoningCharges"),
    Rule::Exact("SiphoningChargesMax"),
    Rule::Exact("SpiritCharges"),
    Rule::Exact("SpiritChargesMax"),
    Rule::Exact("TotalCharges"),
    Rule::Exact("EnemyCurseLimit"),
    Rule::Exact("EnemyMarkLimit"),
    Rule::Exact("GlobalGemAttributeRequirements"),
    Rule::Exact("GlobalItemAttributeRequirements"),
    Rule::Exact("GlobalWeaponAttributeRequirements"),
    Rule::Exact("ShockStackCount"),
    Rule::Exact("CurrentChill"),
    Rule::Exact("CurrentShock"),
    Rule::Exact("MaximumChill"),
    Rule::Exact("MaximumShock"),
    Rule::Prefix("Req"),
    Rule::Prefix("StrRequirementsOn"),
    Rule::Prefix("DexRequirementsOn"),
    Rule::Prefix("IntRequirementsOn"),
];

/// Reports [`MECHANIC`] unsupported, once, when a mod of the actor named one of `reads` (the
/// stat names a defence stage queries) has a tag, or a nested mod's tag, that reads a condition,
/// multiplier or output of [`CONDITIONS`], [`MULTIPLIERS`] or [`OUTPUTS`]. The scan charges a `ModEvals` per name
/// and per mod it visits, before visiting it.
pub(super) fn report_reads(
    ctx: &mut StageCtx<'_>,
    db: Db,
    reads: &[&str],
) -> Result<(), CalcError> {
    let store = ctx.state().mod_db(db.actor)?;
    let read = ctx.query(|world, budget| {
        for (name, bucket) in world.buckets(store)? {
            budget.charge_iter(Counter::ModEvals, 1)?;
            let ModName::Stat(stat) = name else {
                continue;
            };
            if !reads.contains(&stat.pob_name()) {
                continue;
            }
            for modifier in bucket {
                budget.charge_iter(Counter::ModEvals, 1)?;
                if reads_unmodelled(modifier) {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    })?;
    if read {
        ctx.diagnose(DiagnosticKind::Unsupported { mechanic: MECHANIC })?;
    }
    Ok(())
}

/// Whether `modifier`, or a mod nested in its value, has a tag that reads an unmodelled
/// condition, multiplier or output.
fn reads_unmodelled(modifier: &Modifier) -> bool {
    let mut next = Some(modifier);
    while let Some(modifier) = next {
        if modifier.tags.iter().any(|tag| tag_reads(&tag.kind)) {
            return true;
        }
        next = match &modifier.value {
            ModValue::Table(table) => table.nested_mod(),
            _ => None,
        };
    }
    false
}

fn tag_reads(kind: &TagKind) -> bool {
    match kind {
        TagKind::Condition(tag) => any(&tag.vars, &CONDITIONS, VarId::pob_name),
        TagKind::ActorCondition(tag) => tag
            .vars
            .as_ref()
            .is_some_and(|vars| any(vars, &CONDITIONS, VarId::pob_name)),
        TagKind::Multiplier(tag) => {
            any(&tag.vars, &MULTIPLIERS, VarId::pob_name)
                || tag.div_var.as_ref().is_some_and(multiplier)
                || tag
                    .limit
                    .as_ref()
                    .is_some_and(|limit| amount(&limit.amount))
        }
        TagKind::MultiplierThreshold(tag) => {
            any(&tag.vars, &MULTIPLIERS, VarId::pob_name) || amount(&tag.threshold)
        }
        TagKind::PerStat(tag) => {
            any(&tag.stats, &OUTPUTS, OutputName::pob_name)
                || tag.div_var.as_ref().is_some_and(multiplier)
                || tag
                    .limit
                    .as_ref()
                    .is_some_and(|limit| amount(&limit.amount))
        }
        TagKind::PercentStat(tag) => {
            any(&tag.stats, &OUTPUTS, OutputName::pob_name)
                || tag.percent.as_ref().is_some_and(amount)
                || tag
                    .limit
                    .as_ref()
                    .is_some_and(|limit| amount(&limit.amount))
        }
        TagKind::StatThreshold(tag) => {
            let threshold = match &tag.threshold {
                StatAmount::Stat(stat) => matches(stat.pob_name(), &OUTPUTS),
                StatAmount::Value(_) => false,
            };
            threshold
                || any(&tag.stats, &OUTPUTS, OutputName::pob_name)
                || tag.threshold_percent.as_ref().is_some_and(amount)
        }
        TagKind::Unknown(_) => false,
    }
}

/// Whether a name of `set`, as `name` gives it, matches one of `rules`.
fn any<T>(set: &OneOrList<T>, rules: &[Rule], name: fn(&T) -> &'static str) -> bool {
    let items = match set {
        OneOrList::One(item) => slice::from_ref(item),
        OneOrList::List(items) => items,
    };
    items.iter().any(|item| matches(name(item), rules))
}

/// Whether `amount` is an unmodelled multiplier.
fn amount(amount: &Amount) -> bool {
    match amount {
        Amount::Var(var) => multiplier(var),
        Amount::Value(_) => false,
    }
}

fn multiplier(var: &VarId) -> bool {
    matches(var.pob_name(), &MULTIPLIERS)
}

fn matches(name: &str, rules: &[Rule]) -> bool {
    rules.iter().any(|rule| rule.matches(name))
}
