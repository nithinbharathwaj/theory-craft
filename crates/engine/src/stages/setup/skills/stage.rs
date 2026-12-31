//! Stage 10, `setup.skills`: the virtuous mote multipliers, the gem properties and the records of
//! the active effects, and the skill diagnostics.

// Behaviour reference: src/Modules/CalcSetup.lua modDBHasThornsDamage (lines 736-749),
// calcs.initEnv (lines 2094, 2250-2254, 2296-2305, 2318-2322, 2366-2370, 2606-2609, 2666-2669),
// processGrantedEffect (lines 627-649), src/Classes/ItemsTab.lua GetWeaponSetCount
// (lines 1607-1611) @ 868135ae
// Behaviour reference: src/Modules/CalcActiveSkill.lua calcs.buildActiveSkillModList
// (lines 463-485), src/Modules/CalcSetup.lua calcs.initEnv (lines 2710-2722) @ 60e8e7c4

use tc_core::budget::Counter;
use tc_core::model::{ModFlags, ModKind, ModName, Modifier, VarId};
use tc_data::GameData;
use tc_moddb::{KindFilter, QueryCfg};

use super::build::{Builder, Effect, taken_supports};
use super::gem_property::{Ambiguous, BaseNames, GemProperty, Grade, Target, Unreadable};
use super::gems::valid_level;
use super::mod_list::{GemSource, Taken};
use super::supports::{GroupGrades, support_level};
use super::{ActiveEffect, GemInstance, Group, SkillSetup, Unsupported};
use crate::stages::setup::Setup;
use crate::stages::setup::new_mod::NewMod;
use crate::{
    ActorRef, CalcError, DiagnosticKind, EffectState, InvocationId, OutFamily, Stage, StageCtx,
    StageId, SupportState,
};

/// The damage stats a thorns mod adds to.
const THORNS_STATS: [&str; 10] = [
    "PhysicalMin",
    "PhysicalMax",
    "FireMin",
    "FireMax",
    "ColdMin",
    "ColdMax",
    "LightningMin",
    "LightningMax",
    "ChaosMin",
    "ChaosMax",
];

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
        let actor = invocation.actor;
        let skills = self.setup.skills();
        let motes = skills.motes();
        for (name, count) in [
            ("StrengthMoteSkillCount", motes.strength),
            ("DexterityMoteSkillCount", motes.dexterity),
            ("IntelligenceMoteSkillCount", motes.intelligence),
        ] {
            ctx.set_multiplier(actor, VarId::from_pob(name), count)?;
        }
        let mut unsupported = Unsupported(skills.unsupported().to_vec());
        if !unsupported.0.contains(&"skills.thorns") && has_thorns_damage(ctx, actor)? {
            unsupported.add("skills.thorns");
        }
        if skills.third_set_contexts
            && !unsupported.0.contains(&"skills.weapon_set_contexts")
            && has_third_set(ctx, actor)?
        {
            unsupported.add("skills.weapon_set_contexts");
        }
        let properties = self.properties(ctx, actor, &mut unsupported)?;
        if item_supports(ctx, actor)? {
            unsupported.add("skills.item_granted");
        }
        let class = self.setup.class().id;
        let builder = Builder::new(ctx, actor, self.data, class, &mut unsupported)?;
        record_effects(ctx, skills, &properties, &builder, &mut unsupported)?;
        if skills.main_skill().is_none() {
            let skill = builder.default_skill(ctx, &mut unsupported)?;
            ctx.set_default_skill(skill)?;
        }
        for mechanic in unsupported.0 {
            ctx.diagnose(DiagnosticKind::Unsupported { mechanic })?;
        }
        Ok(())
    }
}

/// Whether the actor's ModDb has `ExtraSupport` or `LinkedSupport` mods, the supports items
/// grant.
fn item_supports(ctx: &mut StageCtx<'_>, actor: ActorRef) -> Result<bool, CalcError> {
    let store = ctx.state().mod_db(actor)?;
    let names = ["ExtraSupport", "LinkedSupport"].map(ModName::from_pob);
    let cfg = QueryCfg::default();
    ctx.query(|world, budget| world.has_mod(store, ModKind::List, &cfg, &names, budget))
}

/// The readable gem properties, with the gem base names they may match.
struct Properties {
    list: Vec<(GemProperty, Modifier)>,
    names: BaseNames,
}

impl SkillsStage<'_> {
    /// `modDB:Tabulate("LIST", { slotName = nil }, "GemProperty")`, each value read; notes
    /// `skills.gem_property` for one that does not read.
    fn properties(
        &self,
        ctx: &mut StageCtx<'_>,
        actor: ActorRef,
        unsupported: &mut Unsupported,
    ) -> Result<Properties, CalcError> {
        let store = ctx.state().mod_db(actor)?;
        let names = [ModName::from_pob("GemProperty")];
        let cfg = QueryCfg::default();
        let kinds = KindFilter::Only(ModKind::List);
        let read = ctx.query(|world, budget| {
            let rows = world.tabulate(store, kinds, &cfg, &names, budget)?;
            Ok(rows
                .iter()
                .map(|row| {
                    let property = GemProperty::try_from(&*row.value)?;
                    let global = global_mod(&property, row.modifier);
                    Ok((property, global))
                })
                .collect::<Vec<Result<_, Unreadable>>>())
        })?;
        let total = read.len();
        let list: Vec<_> = read.into_iter().filter_map(Result::ok).collect();
        if list.len() < total {
            unsupported.add("skills.gem_property");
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

/// The `GemGlobal<Key>` skill mod `property` adds when it matches: its value, with the source
/// and first tag of `modifier`, the mod that holds it.
fn global_mod(property: &GemProperty, modifier: &Modifier) -> Modifier {
    let mut global = NewMod::new(property.global_name(), ModKind::Base, property.value()).build();
    global.source.clone_from(&modifier.source);
    global.tags = modifier.tags.iter().take(1).cloned().collect();
    global
}

/// Records each active effect with gem properties applied to it, and its group's best supports
/// with gem properties applied and their levels validated.
fn record_effects(
    ctx: &mut StageCtx<'_>,
    skills: &SkillSetup<'_>,
    properties: &Properties,
    builder: &Builder<'_>,
    unsupported: &mut Unsupported,
) -> Result<(), CalcError> {
    let (supports, effects) = (skills.supports(), skills.effects());
    let work = supports.len().saturating_add(effects.len());
    ctx.charge_iter(work.saturating_mul(properties.list.len()))?;
    ctx.reserve_bytes(supports.len().saturating_mul(3 * size_of::<Grade>()))?;
    let mut graded = Vec::with_capacity(supports.len());
    let mut base = Vec::with_capacity(supports.len());
    for support in supports {
        let saved = Grade {
            level: support.level,
            quality: support.quality,
        };
        let (grade, _) = properties.apply(
            skills,
            (support.group, support.gem),
            Some(false),
            saved,
            unsupported,
        );
        graded.push(Grade {
            level: support_level(support, skills.groups(), grade.level, unsupported),
            quality: grade.quality,
        });
        base.push(Grade {
            level: support_level(support, skills.groups(), saved.level, unsupported),
            quality: saved.quality,
        });
    }
    let applied = applied_supports(ctx, skills, &graded, &base, unsupported)?;
    let grades = effect_grades(ctx, skills, properties, unsupported)?;
    for (index, (effect, (grade, gem_globals))) in effects.iter().zip(&grades).enumerate() {
        let of_group = applied.iter().find(|(group, _)| *group == effect.group);
        let list = of_group.map_or(&[][..], |(_, list)| list.as_slice());
        let group_supports = list
            .iter()
            .filter_map(|&support| {
                let grade = graded.get(support)?;
                Some(SupportState {
                    support,
                    level: grade.level,
                    quality: grade.quality,
                })
            })
            .collect();
        let support_skills: Vec<_> = list
            .iter()
            .filter_map(|&at| {
                Some(Taken {
                    skill: &supports.get(at)?.skill,
                    grade: *graded.get(at)?,
                })
            })
            .collect();
        let granted = Granted {
            skills,
            grades: &grades,
            list,
            taken: &support_skills,
        };
        let inherited = granted.inherited_level(ctx, index, unsupported)?;
        let grade = Grade {
            level: inherited.unwrap_or(grade.level),
            quality: grade.quality,
        };
        let built = effect_of(skills, effect, grade, gem_globals, inherited);
        let skill = builder.build(ctx, built, &support_skills, unsupported)?;
        ctx.push_effect(EffectState {
            effect: index,
            level: grade.level,
            quality: grade.quality,
            stat_set: effect.stat_set,
            supports: group_supports,
            skill,
        })?;
    }
    Ok(())
}

/// Each active effect's grade after its gem properties, with its gem's global mods, in
/// [`SkillSetup::effects`] order.
fn effect_grades(
    ctx: &mut StageCtx<'_>,
    skills: &SkillSetup<'_>,
    properties: &Properties,
    unsupported: &mut Unsupported,
) -> Result<Vec<(Grade, Vec<Modifier>)>, CalcError> {
    let effects = skills.effects();
    ctx.reserve_bytes(
        effects
            .len()
            .saturating_mul(size_of::<(Grade, Vec<Modifier>)>()),
    )?;
    Ok(effects
        .iter()
        .map(|effect| {
            let saved = Grade {
                level: effect.level,
                quality: effect.quality,
            };
            properties.apply(skills, (effect.group, effect.gem), None, saved, unsupported)
        })
        .collect())
}

/// What one effect's inherited level is found from: every effect's grade, and its group's
/// applied supports as indices (`list`) and as the skills can take them (`taken`).
struct Granted<'s, 'd> {
    skills: &'s SkillSetup<'d>,
    grades: &'s [(Grade, Vec<Modifier>)],
    list: &'s [usize],
    taken: &'s [Taken<'s>],
}

impl<'d> Granted<'_, 'd> {
    /// The level effect `index` inherits if a support gem grants it: that of its group's first
    /// other skill, not so granted, that takes this support gem, less corruption, at least 1.
    /// `None` if it is not so granted or no skill takes the gem.
    fn inherited_level(
        &self,
        ctx: &mut StageCtx<'_>,
        index: usize,
        unsupported: &mut Unsupported,
    ) -> Result<Option<f64>, CalcError> {
        let effects = self.skills.effects();
        let Some(effect) = effects.get(index) else {
            return Ok(None);
        };
        if !self.of_support_gem(effect) {
            return Ok(None);
        }
        let supports = self.skills.supports();
        let of_gem: Vec<usize> = (self.list.iter().enumerate())
            .filter(|&(_, &at)| {
                supports
                    .get(at)
                    .is_some_and(|s| s.group == effect.group && s.gem == effect.gem)
            })
            .map(|(position, _)| position)
            .collect();
        if of_gem.is_empty() {
            return Ok(None);
        }
        ctx.charge_iter(
            effects
                .len()
                .saturating_mul(self.taken.len().saturating_add(1)),
        )?;
        for (at, (host, (grade, _))) in effects.iter().zip(self.grades).enumerate() {
            if at == index || host.group != effect.group || self.of_support_gem(host) {
                continue;
            }
            let takes = taken_supports(&host.skill, host.stat_set, self.taken);
            if !takes.iter().any(|position| of_gem.contains(position)) {
                continue;
            }
            let gem = self.instance(host);
            let level = valid_level(&host.skill, gem.and_then(|g| g.gem), grade.level)
                .unwrap_or_else(|| {
                    unsupported.add("skills.gem_level");
                    grade.level
                });
            let corruption = gem.map_or(0.0, |g| g.corrupt_level);
            return Ok(Some((level - corruption).max(1.0)));
        }
        Ok(None)
    }

    /// Whether a support gem grants `effect`'s skill.
    fn of_support_gem(&self, effect: &ActiveEffect) -> bool {
        self.instance(effect).is_some_and(|gem| {
            gem.gem.is_some() && gem.skill.as_ref().is_some_and(|skill| skill.support)
        })
    }

    /// The gem instance `effect` comes from, if any.
    fn instance(&self, effect: &ActiveEffect) -> Option<&GemInstance<'d>> {
        self.skills
            .groups()
            .get(effect.group)
            .and_then(|group| group.gems.get(effect.gem))
    }
}

/// The effect to build for `effect` at `grade`, with its gem, gem instance and `inherited`
/// level.
fn effect_of<'s>(
    skills: &'s SkillSetup<'_>,
    effect: &'s ActiveEffect,
    grade: Grade,
    gem_globals: &'s [Modifier],
    inherited: Option<f64>,
) -> Effect<'s> {
    let instance = skills
        .groups()
        .get(effect.group)
        .and_then(|group| group.gems.get(effect.gem));
    Effect {
        skill: &effect.skill,
        stat_set: effect.stat_set,
        grade,
        gem: instance.and_then(|gem| gem.gem),
        gem_globals,
        source: instance.map(|gem| GemSource {
            level: gem.level,
            quality: gem.quality,
            corrupted: gem.corrupted,
            corrupt_level: gem.corrupt_level,
            from_tree: gem.from_tree,
            stage_count: gem.skill_stage_count,
        }),
        inherited,
    }
}

impl Properties {
    /// `applyGemMods` for the effect of the gem at `(group, gem)`, which only an effect with gem
    /// data takes; `corrupted` overrides the gem's own flag, as a support effect has none. Gives
    /// the grade and the `GemGlobal<Key>` mods of the properties that matched, in order.
    fn apply(
        &self,
        skills: &SkillSetup<'_>,
        (group, gem): (usize, usize),
        corrupted: Option<bool>,
        mut grade: Grade,
        unsupported: &mut Unsupported,
    ) -> (Grade, Vec<Modifier>) {
        let instance = skills
            .groups()
            .get(group)
            .and_then(|g: &Group<'_>| g.gems.get(gem));
        let Some((instance, gem)) = instance.and_then(|i| Some((i, i.gem?))) else {
            return (grade, Vec::new());
        };
        let target = Target {
            gem,
            corrupted: corrupted.unwrap_or(instance.corrupted),
        };
        let mut globals = Vec::new();
        for (property, global) in &self.list {
            match property.apply(target, &self.names, &mut grade) {
                Ok(true) => globals.push(global.clone()),
                Ok(false) => {}
                Err(Ambiguous) => unsupported.add("skills.gem_property"),
            }
        }
        (grade, globals)
    }
}

/// Each processed group's applied supports, as indices into the skill setup's supports: none
/// for a group that takes no supports, else its best supports at their `graded` grades. Notes
/// `skills.support_contexts` when a group with a context effect gets its best supports from
/// other gems than at the `base` grades, without gem properties, the resolution used.
fn applied_supports(
    ctx: &mut StageCtx<'_>,
    skills: &SkillSetup<'_>,
    graded: &[Grade],
    base: &[Grade],
    unsupported: &mut Unsupported,
) -> Result<Vec<(usize, Vec<usize>)>, CalcError> {
    let supports = skills.supports();
    ctx.charge_iter(supports.len().saturating_mul(supports.len()))?;
    let has_context = |group: usize| {
        let effects = skills.effects().iter();
        effects
            .filter(|effect| effect.group == group)
            .any(|effect| effect.skill.support_context.is_some())
    };
    let takes_none = |group: usize| {
        let group = skills.groups().get(group);
        group.is_some_and(|group| group.no_supports)
    };
    let groups = GroupGrades { graded, base };
    let applied = groups.applied(supports, has_context, takes_none, unsupported);
    Ok(applied)
}

/// `modDBHasThornsDamage`: whether the actor's ModDb holds a `BASE` mod with the `Thorns` flag
/// on a damage stat, whatever its tags. Charges a `ModEvals` per name and per mod it visits.
fn has_thorns_damage(ctx: &mut StageCtx<'_>, actor: ActorRef) -> Result<bool, CalcError> {
    let store = ctx.state().mod_db(actor)?;
    ctx.query(|world, budget| {
        for (name, bucket) in world.buckets(store)? {
            budget.charge_iter(Counter::ModEvals, 1)?;
            let ModName::Stat(stat) = name else {
                continue;
            };
            if !THORNS_STATS.contains(&stat.pob_name()) {
                continue;
            }
            for modifier in bucket {
                budget.charge_iter(Counter::ModEvals, 1)?;
                if modifier.kind == ModKind::Base && modifier.flags.contains(ModFlags::THORNS) {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    })
}

/// `modDB:Flag(nil, "AdditionalWeaponSet")`.
fn has_third_set(ctx: &mut StageCtx<'_>, actor: ActorRef) -> Result<bool, CalcError> {
    let store = ctx.state().mod_db(actor)?;
    let names = [ModName::from_pob("AdditionalWeaponSet")];
    ctx.query(|world, budget| world.flag(store, &QueryCfg::default(), &names, budget))
}
