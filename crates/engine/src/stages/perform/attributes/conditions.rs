//! The conditions `doActorAttribsConditions` sets before it evaluates the attributes, from the
//! actor's loadout, its main skill and its ModDb (design note 0004 §3).

// Behaviour reference: CalcPerform.lua doActorAttribsConditions (lines 571-628),
// hasExposureSource (lines 388-399) @ 868135ae
// Behaviour reference: CalcPerform.lua doActorAttribsConditions (lines 587-595) @ 60e8e7c4b

use std::slice;

use tc_core::budget::Counter;
use tc_core::model::{
    ActorLink, ModKind, ModValue, Modifier, OneOrList, SkillTypeId, TagKind, VarId, VarSet,
};

use super::{Db, NewMod, loadout};
use crate::stages::setup::new_mod::multiplier;
use tc_data::GameData;

use crate::stages::setup::tables::Tables;
use crate::{CalcError, DiagnosticKind, SkillRef, StageCtx};

/// The conditions PoB sets from the main skill's flags and types (`AttackedRecently` when it is
/// an attack, and so on), which stay undecided when the actor has no main skill.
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
pub(super) fn before_attributes(
    ctx: &mut StageCtx<'_>,
    db: Db,
    data: &GameData,
    main: Option<&SkillRef>,
) -> Result<Undecided, CalcError> {
    let mut undecided = Undecided::default();
    loadout::set(ctx, db.actor, data)?;
    if db.condition(ctx, "Combat")? {
        match main {
            Some(main) => main_skill(ctx, db, Tables::new(data), main)?,
            None => (undecided.0).extend(MAIN_SKILL_CONDITIONS.map(VarId::from_pob)),
        }
        for (condition, chance, flag) in AILMENTS {
            ailment(ctx, db, main, &mut undecided, condition, chance, flag)?;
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
/// where `NeverCrit` is read with the main skill's cfg. Without a main skill, an ailment that
/// only `CritAlwaysAltAilments` could decide is undecided.
fn ailment(
    ctx: &mut StageCtx<'_>,
    db: Db,
    main: Option<&SkillRef>,
    undecided: &mut Undecided,
    condition: &str,
    chance: &str,
    flag: Option<&str>,
) -> Result<(), CalcError> {
    let var = VarId::from_pob(condition);
    let mut holds = db.sum(ctx, ModKind::Base, chance)? > 0.0;
    if let Some(main) = main
        && !holds
        && db.flag(ctx, "CritAlwaysAltAilments")?
    {
        let cfg = ctx.skill_calc(main)?.cfg().clone();
        holds = !db.flag_cfg(ctx, &cfg, "NeverCrit")?;
    }
    if !holds && let Some(flag) = flag {
        holds = db.flag(ctx, flag)?;
    }
    if holds {
        ctx.set_condition(db.actor, var, true)
    } else {
        if main.is_none() && db.flag(ctx, "CritAlwaysAltAilments")? {
            undecided.0.push(var);
        }
        Ok(())
    }
}

/// The conditions the main skill's flags and types set, and the mods of the form it takes.
fn main_skill(
    ctx: &mut StageCtx<'_>,
    db: Db,
    tables: Tables<'_>,
    main: &SkillRef,
) -> Result<(), CalcError> {
    let calc = ctx.skill_calc(main)?;
    let flag = |name: &str| calc.flags.contains(name);
    let types = &calc.cfg().skill.types;
    let has_type = |name: &'static str| -> Result<bool, CalcError> {
        let id = tables.optional_constant("SkillType", name)?;
        Ok(id
            .and_then(SkillTypeId::from_pob)
            .is_some_and(|id| types.contains(&id)))
    };
    let placed = flag("trap") || flag("mine") || flag("totem");
    let mut set: Vec<&str> = Vec::new();
    if !calc.data.truthy("triggered") && !placed {
        if flag("attack") {
            set.push("AttackedRecently");
        } else if flag("spell") {
            set.push("CastSpellRecently");
        }
        for (name, var) in [
            ("Movement", "UsedMovementSkillRecently"),
            ("Vaal", "UsedVaalSkillRecently"),
            ("Channel", "Channelling"),
        ] {
            if has_type(name)? {
                set.push(var);
            }
        }
        if flag("minion") && !flag("duration") {
            set.push("UsedMinionSkillRecently");
        }
    }
    let mut forms = Vec::new();
    for (name, var) in [
        ("Bear", "BearForm"),
        ("Wolf", "WolfForm"),
        ("Wyvern", "WyvernForm"),
    ] {
        if has_type(name)? {
            set.extend(["Shapeshifted", var]);
            forms.push(name);
        }
    }
    if flag("hit") && !flag("fakeHit") && !placed {
        set.push("HitRecently");
        if flag("spell") {
            set.push("HitSpellRecently");
        }
    }
    if flag("totem") {
        set.extend(["HaveTotem", "SummonedTotemRecently"]);
        if flag("hit") {
            set.push("TotemsHitRecently");
            if flag("spell") {
                set.push("TotemsSpellHitRecently");
            }
        }
    }
    if flag("mine") {
        set.push("DetonatedMinesRecently");
    }
    if flag("trap") {
        set.push("TriggeredTrapsRecently");
    }
    for var in set {
        ctx.set_condition(db.actor, VarId::from_pob(var), true)?;
    }
    for form in forms {
        for modifier in form_mods(form) {
            ctx.add_mod(db.actor, modifier)?;
        }
    }
    Ok(())
}

/// The mods a form adds to the actor.
fn form_mods(form: &str) -> Vec<Modifier> {
    let new = |name: &str, kind: ModKind, value: f64, source: &str| {
        NewMod::new(name, kind, value).source(source)
    };
    match form {
        "Bear" => {
            let mut mods: Vec<Modifier> = ["Fire", "Cold", "Lightning"]
                .iter()
                .map(|kind| {
                    let name = format!("ArmourAppliesTo{kind}DamageTaken");
                    new(&name, ModKind::Base, 30.0, "Bear Form").build()
                })
                .collect();
            let level = multiplier("Level").base(10.0);
            mods.push(
                new("Armour", ModKind::Base, 10.0, "Bear Form")
                    .tag(level.into())
                    .build(),
            );
            mods
        }
        "Wolf" => vec![new("MovementSpeed", ModKind::Inc, 30.0, "Wolf Form").build()],
        _ => [
            "EnergyShieldRechargeFaster",
            "StunThreshold",
            "AilmentThreshold",
        ]
        .iter()
        .map(|name| new(name, ModKind::Inc, 50.0, "Wyvern Form").build())
        .collect(),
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
