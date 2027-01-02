//! The conditions `doActorAttribsConditions` sets before it evaluates the attributes, from the
//! actor's loadout, its main skill and its ModDb (design note 0004 §3).

// Behaviour reference: CalcPerform.lua doActorAttribsConditions (lines 273-486),
// hasExposureSource (lines 188-199) @ 0ed218c5
// Behaviour reference: CalcPerform.lua doActorAttribsConditions (lines 587-595) @ 60e8e7c4b

use std::slice;

use tc_core::budget::Counter;
use tc_core::model::{ActorLink, ModKind, ModValue, Modifier, OneOrList, TagKind, VarId, VarSet};

use super::{Db, NewMod};
use crate::{CalcError, DiagnosticKind, StageCtx};

/// The conditions PoB sets from the main skill's flags and types (`AttackedRecently` when it is
/// an attack, and so on). Skill setup is not modelled yet, so none is set.
const MAIN_SKILL_CONDITIONS: [&str; 19] = [
    "AttackedRecently",
    "CastSpellRecently",
    "UsedMovementSkillRecently",
    "UsedMinionSkillRecently",
    "UsedVaalSkillRecently",
    "UsedGlorySkillInPast20Sec",
    "Channelling",
    "Shapeshifted",
    "BearForm",
    "WolfForm",
    "WyvernForm",
    "HitRecently",
    "HitSpellRecently",
    "HaveTotem",
    "SummonedTotemRecently",
    "TotemsHitRecently",
    "TotemsSpellHitRecently",
    "DetonatedMinesRecently",
    "TriggeredTrapsRecently",
];

/// The flags that apply a shrine or `Gigantic`, whose mods are not modelled yet.
const SHRINES: [&str; 5] = [
    "LesserMassiveShrine",
    "LesserBrutalShrine",
    "DiamondShrine",
    "MassiveShrine",
    "Gigantic",
];

/// The ailment conditions: each holds when the chance's `BASE` sum is above 0 or the flag (if
/// any) is set, and otherwise depends on the main skill when `CritAlwaysAltAilments` is set.
const AILMENTS: [(&str, &str, Option<&str>); 3] = [
    (
        "CanInflictScorch",
        "EnemyScorchChance",
        Some("IgniteCanScorch"),
    ),
    ("CanInflictBrittle", "EnemyBrittleChance", None),
    ("CanInflictSap", "EnemySapChance", None),
];

/// The exposure conditions: the condition, the chance that applies it, and its `FLAG` mod.
const EXPOSURES: [(&str, &str, &str); 3] = [
    (
        "CanApplyFireExposure",
        "FireExposureChance",
        "Condition:CanApplyFireExposure",
    ),
    (
        "CanApplyColdExposure",
        "ColdExposureChance",
        "Condition:CanApplyColdExposure",
    ),
    (
        "CanApplyLightningExposure",
        "LightningExposureChance",
        "Condition:CanApplyLightningExposure",
    ),
];

/// The conditions this stage could not decide, because they depend on the main skill.
#[derive(Debug, Default)]
pub(super) struct Undecided(Vec<VarId>);

/// Sets the conditions that come before the attributes, and returns those that depend on the
/// main skill: the loadout's, then, in combat, the main skill's and the ailments', then, in
/// effective mode, the exposures'. A shrine flag is reported unsupported.
pub(super) fn before_attributes(ctx: &mut StageCtx<'_>, db: Db) -> Result<Undecided, CalcError> {
    let mut undecided = Undecided::default();
    for var in ["OffHandIsEmpty", "Unarmed", "Unencumbered"] {
        ctx.set_condition(db.actor, VarId::from_pob(var), true)?;
    }
    if db.condition(ctx, "Combat")? {
        undecided
            .0
            .extend(MAIN_SKILL_CONDITIONS.map(VarId::from_pob));
        for (condition, chance, flag) in AILMENTS {
            ailment(ctx, db, &mut undecided, condition, chance, flag)?;
        }
        for shrine in SHRINES {
            if db.flag(ctx, shrine)? {
                let mechanic = "perform.shrines";
                ctx.diagnose(DiagnosticKind::Unsupported { mechanic })?;
                break;
            }
        }
    }
    if db.condition(ctx, "Effective")? {
        for names in EXPOSURES {
            exposure(ctx, db, &mut undecided, names)?;
        }
    }
    Ok(undecided)
}

/// One ailment condition: `chance > 0 or (CritAlwaysAltAilments and not NeverCrit) or flag`,
/// where `NeverCrit` is read with the main skill's cfg.
fn ailment(
    ctx: &mut StageCtx<'_>,
    db: Db,
    undecided: &mut Undecided,
    condition: &str,
    chance: &str,
    flag: Option<&str>,
) -> Result<(), CalcError> {
    let var = VarId::from_pob(condition);
    let mut holds = db.sum(ctx, ModKind::Base, chance)? > 0.0;
    if !holds && let Some(flag) = flag {
        holds = db.flag(ctx, flag)?;
    }
    if holds {
        ctx.set_condition(db.actor, var, true)
    } else {
        if db.flag(ctx, "CritAlwaysAltAilments")? {
            undecided.0.push(var);
        }
        Ok(())
    }
}

/// An exposure condition with its `FLAG` mod, when the actor's own mods give a chance to inflict
/// the exposure or `InflictExposure`. Otherwise PoB also looks in the active skills' mod lists,
/// which are not modelled yet, so the condition is undecided.
fn exposure(
    ctx: &mut StageCtx<'_>,
    db: Db,
    undecided: &mut Undecided,
    (condition, chance, flag): (&str, &str, &str),
) -> Result<(), CalcError> {
    let var = VarId::from_pob(condition);
    let chance = db.sum(ctx, ModKind::Base, chance)? > 0.0;
    if !chance && !db.has_mod(ctx, ModKind::Flag, "InflictExposure")? {
        undecided.0.push(var);
        return Ok(());
    }
    ctx.set_condition(db.actor, var, true)?;
    let modifier = NewMod::new(flag, ModKind::Flag, true).source("Exposure");
    ctx.add_mod(db.actor, modifier.build())
}

/// Reports `perform.main_skill_conditions` unsupported when a mod of the actor or of its enemy
/// has a `Condition` or `ActorCondition` tag that reads one of the actor's undecided conditions:
/// a `Condition` tag or an `ActorCondition` tag without an actor on the actor's own mods, or an
/// `ActorCondition` tag whose actor link reaches the actor. A mod nested in a value is applied to
/// an actor its consumer chooses, so any such tag in it counts.
pub(super) fn report_read(
    ctx: &mut StageCtx<'_>,
    db: Db,
    undecided: &Undecided,
) -> Result<(), CalcError> {
    if undecided.0.is_empty() {
        return Ok(());
    }
    let enemy = ctx.state().resolve(db.actor, ActorLink::Enemy);
    let actors = [Some(db.actor), enemy.filter(|enemy| *enemy != db.actor)];
    for owner in actors.into_iter().flatten() {
        let reach = Reach {
            own: owner == db.actor,
            links: ActorLink::ALL.map(|link| ctx.state().resolve(owner, link) == Some(db.actor)),
        };
        let store = ctx.state().mod_db(owner)?;
        let read = ctx.query(|world, budget| {
            for (_, bucket) in world.buckets(store)? {
                for modifier in bucket {
                    budget.charge_iter(Counter::ModEvals, 1)?;
                    if reach.reads(modifier, &undecided.0) {
                        return Ok(true);
                    }
                }
            }
            Ok(false)
        })?;
        if read {
            let mechanic = "perform.main_skill_conditions";
            return ctx.diagnose(DiagnosticKind::Unsupported { mechanic });
        }
    }
    Ok(())
}

/// Which condition tags on one actor's mods read the stage's actor: its own `Condition` tags
/// when it is that actor, and its `ActorCondition` tags whose link, by position in
/// [`ActorLink::ALL`], reaches that actor.
struct Reach {
    own: bool,
    links: [bool; ActorLink::ALL.len()],
}

impl Reach {
    /// Whether `modifier`, or a mod nested in its value, has a tag that reads one of `vars` on
    /// the stage's actor.
    fn reads(&self, modifier: &Modifier, vars: &[VarId]) -> bool {
        let mut next = Some(modifier);
        let mut nested = false;
        while let Some(modifier) = next {
            let tags = modifier.tags.iter().filter_map(|tag| match &tag.kind {
                TagKind::Condition(tag) => (nested || self.own).then_some(&tag.vars),
                TagKind::ActorCondition(tag) => {
                    let reaches = match tag.actor {
                        None => self.own,
                        Some(link) => self.reaches(link),
                    };
                    (nested || reaches).then_some(tag.vars.as_ref()).flatten()
                }
                _ => None,
            });
            if tags.flat_map(names).any(|var| vars.contains(var)) {
                return true;
            }
            nested = true;
            next = match &modifier.value {
                ModValue::Table(table) => table.nested_mod(),
                _ => None,
            };
        }
        false
    }

    fn reaches(&self, link: ActorLink) -> bool {
        ActorLink::ALL
            .iter()
            .zip(self.links)
            .any(|(each, reaches)| *each == link && reaches)
    }
}

fn names(vars: &VarSet) -> &[VarId] {
    match vars {
        OneOrList::One(var) => slice::from_ref(var),
        OneOrList::List(vars) => vars,
    }
}
