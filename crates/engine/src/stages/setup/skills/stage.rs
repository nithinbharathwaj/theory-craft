//! Stage 10, `setup.skills`: the virtuous mote multipliers, the gem properties and the records of
//! the active effects, and the skill diagnostics.

// Behaviour reference: src/Modules/CalcSetup.lua calcs.initEnv (lines 2250-2254, 2296-2305,
// 2318-2322, 2366-2370, 2666-2669), processGrantedEffect (lines 627-649) @ 868135ae

use tc_core::model::{ModKind, ModName, VarId};
use tc_data::GameData;
use tc_moddb::{KindFilter, QueryCfg};

use super::gem_property::{BaseNames, GemProperty, Grade, Target};
use super::{Group, SkillSetup};
use crate::stages::setup::Setup;
use crate::{
    ActorRef, CalcError, DiagnosticKind, EffectState, InvocationId, OutFamily, Stage, StageCtx,
    StageId, SupportState,
};

/// Sets the actor's `StrengthMoteSkillCount`, `DexterityMoteSkillCount` and
/// `IntelligenceMoteSkillCount` multipliers, records each active effect with gem properties
/// applied, and reports each skill mechanic the build uses that the engine does not model.
#[derive(Debug)]
pub(in crate::stages::setup) struct SkillsStage<'d> {
    /// The resolved setup, whose skill setup the stage reads.
    pub(in crate::stages::setup) setup: &'d Setup<'d>,
    /// The game data, whose gems the gem properties match by name.
    pub(in crate::stages::setup) data: &'d GameData,
}

impl Stage for SkillsStage<'_> {
    fn id(&self) -> StageId {
        StageId::new("setup.skills")
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let skills = self.setup.skills();
        let motes = skills.motes();
        for (name, count) in [
            ("StrengthMoteSkillCount", motes.strength),
            ("DexterityMoteSkillCount", motes.dexterity),
            ("IntelligenceMoteSkillCount", motes.intelligence),
        ] {
            ctx.set_multiplier(invocation.actor, VarId::from_pob(name), count)?;
        }
        let mut unsupported = skills.unsupported().to_vec();
        let properties = self.properties(ctx, invocation.actor, &mut unsupported)?;
        record_effects(ctx, skills, &properties, &mut unsupported)?;
        for mechanic in unsupported {
            ctx.diagnose(DiagnosticKind::Unsupported { mechanic })?;
        }
        Ok(())
    }
}

/// The readable gem properties, with the gem base names they may match.
struct Properties {
    list: Vec<GemProperty>,
    names: BaseNames,
}

impl SkillsStage<'_> {
    /// `modDB:Tabulate("LIST", { slotName = nil }, "GemProperty")`, each value read; notes
    /// `skills.gem_property` for one that does not read.
    fn properties(
        &self,
        ctx: &mut StageCtx<'_>,
        actor: ActorRef,
        unsupported: &mut Vec<&'static str>,
    ) -> Result<Properties, CalcError> {
        let store = ctx.state().mod_db(actor)?;
        let names = [ModName::from_pob("GemProperty")];
        let cfg = QueryCfg::default();
        let kinds = KindFilter::Only(ModKind::List);
        let read = ctx.query(|world, budget| {
            let rows = world.tabulate(store, kinds, &cfg, &names, budget)?;
            Ok(rows
                .iter()
                .map(|row| GemProperty::try_from(&*row.value))
                .collect::<Vec<_>>())
        })?;
        let total = read.len();
        let list: Vec<_> = read.into_iter().filter_map(Result::ok).collect();
        if list.len() < total {
            note(unsupported, "skills.gem_property");
        }
        let names = if list.is_empty() {
            BaseNames::default()
        } else {
            ctx.charge_iter(self.data.gems().len())?;
            ctx.reserve_bytes(BaseNames::bytes(self.data))?;
            BaseNames::new(self.data)
        };
        Ok(Properties { list, names })
    }
}

/// Records each active effect with gem properties applied to it and to its group's supports.
fn record_effects(
    ctx: &mut StageCtx<'_>,
    skills: &SkillSetup<'_>,
    properties: &Properties,
    unsupported: &mut Vec<&'static str>,
) -> Result<(), CalcError> {
    let mut apply = |group: usize, gem: usize, corrupted: Option<bool>, grade: Grade| {
        let gem = skills
            .groups()
            .get(group)
            .and_then(|g: &Group<'_>| g.gems.get(gem));
        let Some(instance) = gem else {
            return grade;
        };
        let Some(gem) = instance.gem else {
            return grade;
        };
        let target = Target {
            gem,
            corrupted: corrupted.unwrap_or(instance.corrupted),
        };
        let mut grade = grade;
        for property in &properties.list {
            if property
                .apply(target, &properties.names, &mut grade)
                .is_err()
            {
                note(unsupported, "skills.gem_property");
            }
        }
        grade
    };
    let supports = skills.supports();
    ctx.charge_iter(supports.len().saturating_mul(properties.list.len()))?;
    ctx.reserve_bytes(supports.len().saturating_mul(std::mem::size_of::<Grade>()))?;
    let graded: Vec<_> = supports
        .iter()
        .map(|support| {
            let grade = Grade {
                level: support.level,
                quality: support.quality,
            };
            apply(support.group, support.gem, Some(false), grade)
        })
        .collect();
    let effects = skills.effects();
    ctx.charge_iter(
        effects
            .len()
            .saturating_mul(properties.list.len() + supports.len()),
    )?;
    for (index, effect) in effects.iter().enumerate() {
        let grade = Grade {
            level: effect.level,
            quality: effect.quality,
        };
        let grade = apply(effect.group, effect.gem, None, grade);
        let group_supports = supports
            .iter()
            .zip(&graded)
            .enumerate()
            .filter(|(_, (support, _))| support.group == effect.group)
            .map(|(support, (_, grade))| SupportState {
                support,
                level: grade.level,
                quality: grade.quality,
            })
            .collect();
        ctx.push_effect(EffectState {
            effect: index,
            level: grade.level,
            quality: grade.quality,
            stat_set: effect.stat_set,
            supports: group_supports,
        })?;
    }
    Ok(())
}

/// Notes `mechanic` once.
fn note(unsupported: &mut Vec<&'static str>, mechanic: &'static str) {
    if !unsupported.contains(&mechanic) {
        unsupported.push(mechanic);
    }
}
