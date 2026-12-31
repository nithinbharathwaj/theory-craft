//! Stage 10, `setup.skills`: the virtuous mote multipliers, the gem properties and the records of
//! the active effects, and the skill diagnostics.

// Behaviour reference: src/Modules/CalcSetup.lua modDBHasThornsDamage (lines 736-749),
// calcs.initEnv (lines 2094, 2250-2254, 2296-2305, 2318-2322, 2366-2370, 2606-2609, 2666-2669),
// processGrantedEffect (lines 627-649), § socketed support gems (lines 2675-2731),
// src/Classes/ItemsTab.lua GetWeaponSetCount (lines 1607-1611) @ 868135ae

use tc_build::{ConfigSet, ConfigValue};
use tc_core::budget::Counter;
use tc_core::model::{ModFlags, ModKind, ModName, Modifier, VarId};
use tc_data::{Colour, ConfigDefaults, ConfigInput, GameData, Skill};
use tc_moddb::{KindFilter, QueryCfg};

use super::build::{Builder, Effect};
use super::gem_property::{Ambiguous, BaseNames, GemProperty, Grade, Target, Unreadable};
use super::mod_list::{GemSource, Taken};
use super::supports::{GroupGrades, support_level};
use super::weapons::set_weapons;
use super::{ActiveEffect, Group, MoteCounts, SkillSetup, SupportEffect, Unsupported};
use crate::stages::setup::Setups;
use crate::stages::setup::gear::Gear;
use crate::stages::setup::new_mod::NewMod;
use crate::{
    ActorRef, CalcError, DiagnosticKind, EffectState, InvocationId, OutFamily, SkillRef, Stage,
    StageCtx, StageId, SupportState,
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
    /// The resolved setups, whose skill setup of the state's key the stage reads.
    pub(in crate::stages::setup) setups: &'d Setups<'d>,
    /// The game data, whose gems the gem properties match by name.
    pub(in crate::stages::setup) data: &'d GameData,
    /// The gear, whose hand slots' items give the weapons.
    pub(in crate::stages::setup) gear: Gear<'d>,
    /// The saved config, whose enemy distance the skill cfgs take.
    pub(in crate::stages::setup) config: &'d ConfigSet,
}

pub(in crate::stages::setup) fn set_support_gems(
    ctx: &mut StageCtx<'_>,
    actor: ActorRef,
    skills: &SkillSetup<'_>,
) -> Result<(), CalcError> {
    let [red, green, blue] = support_gems(skills);
    for (name, count) in [
        ("RedSupportGems", red),
        ("GreenSupportGems", green),
        ("BlueSupportGems", blue),
    ] {
        let var = VarId::from_pob(name);
        let held = ctx.state().multiplier(actor, &var)?;
        ctx.set_multiplier(actor, var, held + f64::from(count))?;
    }
    let majority = if red > green && red > blue {
        Some("MajorityRedSocketedSupports")
    } else if green > red && green > blue {
        Some("MajorityGreenSocketedSupports")
    } else if blue > red && blue > green {
        Some("MajorityBlueSocketedSupports")
    } else {
        None
    };
    if let Some(var) = majority {
        ctx.set_condition(actor, VarId::from_pob(var), true)?;
    }
    let most = red.max(green).max(blue);
    if most > 0 {
        for (name, count) in [
            ("MostNumerousRedSocketedSupports", red),
            ("MostNumerousGreenSocketedSupports", green),
            ("MostNumerousBlueSocketedSupports", blue),
        ] {
            ctx.set_condition(actor, VarId::from_pob(name), count == most)?;
        }
    }
    Ok(())
}

fn support_gems(skills: &SkillSetup<'_>) -> [u32; 3] {
    let [mut red, mut green, mut blue] = [0_u32; 3];
    let mut supports = skills.supports().iter().peekable();
    while let Some(support) = supports.next() {
        let gem = (support.group, support.gem);
        let last = supports
            .peek()
            .is_none_or(|next| (next.group, next.gem) != gem);
        let enabled = (skills.groups().get(support.group)).is_some_and(|group| group.enabled);
        if !last || !enabled || support.skill.hidden {
            continue;
        }
        let count = match support.skill.colour {
            Some(Colour::Red) => &mut red,
            Some(Colour::Green) => &mut green,
            Some(Colour::Blue) => &mut blue,
            Some(Colour::White) | None => continue,
        };
        *count = count.saturating_add(1);
    }
    [red, green, blue]
}

/// The enemy's distance, PoB's `configInput.enemyDistance or configPlaceholder.enemyDistance`
/// with each table the saved one over the default one.
fn enemy_distance(saved: &ConfigSet, defaults: &ConfigDefaults) -> Option<f64> {
    const NAME: &str = "enemyDistance";
    let input = match saved.inputs.get(NAME) {
        Some(ConfigValue::Number(distance)) => Some(*distance),
        Some(_) => None,
        None => match defaults.inputs.get(NAME) {
            Some(ConfigInput::Number(distance)) => Some(*distance),
            _ => None,
        },
    };
    let placeholder = saved
        .placeholders
        .get(NAME)
        .or(defaults.placeholders.get(NAME));
    input.or(placeholder.copied())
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
        let setup = ctx.setup(self.setups)?;
        let skills = setup.skills();
        set_mote_multipliers(ctx, actor, skills.motes())?;
        set_support_gems(ctx, actor, skills)?;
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
        let third_set_items = skills.third_set_item_grants && has_third_set(ctx, actor)?;
        if third_set_items || item_supports(ctx, actor)? {
            unsupported.add("skills.item_granted");
        }
        let class = setup.class().id;
        let held = self.gear.hands(ctx)?;
        let hands = set_weapons(ctx, actor, self.data, class, held, &mut unsupported)?;
        let distance = enemy_distance(self.config, self.data.config_defaults());
        let builder = Builder::new(ctx, actor, self.data, hands, distance)?;
        let recorded = record_effects(
            ctx,
            self.data,
            skills,
            &properties,
            &builder,
            &mut unsupported,
        )?;
        let main = match recorded {
            Some(main) => main,
            None => {
                let skill = builder.default_skill(ctx, &mut unsupported)?;
                let main = skill.mod_list.clone();
                ctx.set_default_skill(skill)?;
                main
            }
        };
        ctx.set_main_skill(actor, main)?;
        for mechanic in unsupported.0 {
            ctx.diagnose(DiagnosticKind::Unsupported { mechanic })?;
        }
        Ok(())
    }
}

/// Sets `actor`'s `StrengthMoteSkillCount`, `DexterityMoteSkillCount` and
/// `IntelligenceMoteSkillCount` multipliers to `motes`.
pub(in crate::stages::setup) fn set_mote_multipliers(
    ctx: &mut StageCtx<'_>,
    actor: ActorRef,
    motes: MoteCounts,
) -> Result<(), CalcError> {
    for (name, count) in [
        ("StrengthMoteSkillCount", motes.strength),
        ("DexterityMoteSkillCount", motes.dexterity),
        ("IntelligenceMoteSkillCount", motes.intelligence),
    ] {
        ctx.set_multiplier(actor, VarId::from_pob(name), count)?;
    }
    Ok(())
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
/// with gem properties applied and their levels validated. Returns the main skill's ref, if the
/// skill setup has a main skill.
fn record_effects(
    ctx: &mut StageCtx<'_>,
    data: &GameData,
    skills: &SkillSetup<'_>,
    properties: &Properties,
    builder: &Builder<'_>,
    unsupported: &mut Unsupported,
) -> Result<Option<SkillRef>, CalcError> {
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
    let prepared = prepare(data, skills, properties, (&applied, &graded), unsupported)?;
    let inheriting = effects.iter().filter(|e| e.from_support_gem).count();
    ctx.charge_iter(inheriting.saturating_mul(effects.len()))?;
    let inherited = inherited_levels(skills, effects, &prepared);
    let mut main = None;
    for (index, (effect, prepared)) in effects.iter().zip(&prepared).enumerate() {
        let group_supports = (prepared.list.iter())
            .filter_map(|&support| {
                let grade = graded.get(support)?;
                Some(SupportState {
                    support,
                    level: grade.level,
                    quality: grade.quality,
                })
            })
            .collect();
        let mut grade = prepared.grade;
        let inherited = inherited.get(index).copied().flatten();
        if let Some(level) = inherited {
            grade.level = level;
        }
        let mut built = effect_of(skills, effect, grade, &prepared.gem_globals);
        built.inherited = inherited.is_some();
        let support_skills: Vec<Taken<'_>> = prepared.taken.iter().map(|(_, t)| *t).collect();
        let skill = builder.build(ctx, built, &support_skills, unsupported)?;
        if skills.main_skill == Some(index) {
            main = Some(skill.mod_list.clone());
        }
        ctx.push_effect(EffectState {
            effect: index,
            level: grade.level,
            quality: grade.quality,
            stat_set: effect.stat_set,
            supports: group_supports,
            skill,
        })?;
    }
    Ok(main)
}

/// Each active effect of `skills` with gem properties applied, with its group's applied supports
/// from `applied` at their grades `graded`.
fn prepare<'s>(
    data: &GameData,
    skills: &'s SkillSetup<'_>,
    properties: &Properties,
    (applied, graded): (&'s [(usize, Vec<usize>)], &[Grade]),
    unsupported: &mut Unsupported,
) -> Result<Vec<Prepared<'s>>, CalcError> {
    let (supports, effects) = (skills.supports(), skills.effects());
    let mut prepared = Vec::with_capacity(effects.len());
    for effect in effects {
        let saved = Grade {
            level: effect.level,
            quality: effect.quality,
        };
        let (grade, gem_globals) =
            properties.apply(skills, (effect.group, effect.gem), None, saved, unsupported);
        let of_group = applied.iter().find(|(group, _)| *group == effect.group);
        let list = of_group.map_or(&[][..], |(_, list)| list.as_slice());
        let mut taken = Vec::with_capacity(list.len());
        for &at in list {
            let (Some(support), Some(&grade)) = (supports.get(at), graded.get(at)) else {
                continue;
            };
            let colour = gem_colour(data, skills, support)?;
            taken.push((
                at,
                Taken {
                    skill: &support.skill,
                    grade,
                    colour,
                },
            ));
        }
        prepared.push(Prepared {
            grade,
            gem_globals,
            list,
            taken,
        });
    }
    Ok(prepared)
}

/// An active effect with gem properties applied: its grade and global gem mods, its group's
/// applied supports as indices into the support effects, and those it can take, each with its
/// index.
struct Prepared<'s> {
    grade: Grade,
    gem_globals: Vec<Modifier>,
    list: &'s [usize],
    taken: Vec<(usize, Taken<'s>)>,
}

/// The level each effect inherits, PoB's `supportGrantedInheritedLevel`: an effect whose gem's
/// granted effect is a support takes the level of the first other effect of its group, not
/// from such a gem, that takes a support of its gem, as `validateGemLevel` leaves it, less that
/// effect's gem corruption, at least 1.
fn inherited_levels(
    skills: &SkillSetup<'_>,
    effects: &[ActiveEffect],
    prepared: &[Prepared<'_>],
) -> Vec<Option<f64>> {
    let supports = skills.supports();
    let inherits = |at: usize, effect: &ActiveEffect| {
        (effects.iter().zip(prepared).enumerate()).find_map(|(other, (peer, state))| {
            if other == at || peer.group != effect.group || peer.from_support_gem {
                return None;
            }
            let built = effect_of(skills, peer, state.grade, &state.gem_globals);
            let candidates: Vec<&Skill> = state.taken.iter().map(|(_, t)| t.skill).collect();
            let applies = (built.taken_supports(&candidates).into_iter())
                .filter_map(|taken| state.taken.get(taken))
                .filter_map(|&(support, _)| supports.get(support))
                .any(|support| support.group == effect.group && support.gem == effect.gem);
            let corruption = built.source.map_or(0.0, |gem| gem.corrupt_level);
            applies.then(|| (built.valid_level() - corruption).max(1.0))
        })
    };
    (effects.iter().enumerate())
        .map(|(at, effect)| {
            effect
                .from_support_gem
                .then(|| inherits(at, effect))
                .flatten()
        })
        .collect()
}

/// The colour of the granted effect of `support`'s gem, `gemData.grantedEffect.color`; none
/// without gem data.
fn gem_colour(
    data: &GameData,
    skills: &SkillSetup<'_>,
    support: &SupportEffect,
) -> Result<Option<Colour>, CalcError> {
    let gem = (skills.groups().get(support.group))
        .and_then(|group| group.gems.get(support.gem))
        .and_then(|instance| instance.gem);
    let Some(gem) = gem else {
        return Ok(None);
    };
    if *gem.granted_effect == *support.skill.id {
        return Ok(support.skill.colour);
    }
    let granted = data
        .skill(&gem.granted_effect)
        .map_err(CalcError::SkillData)?;
    Ok(granted.and_then(|skill| skill.colour))
}

/// The effect to build for `effect` at `grade`, with its gem and gem instance.
fn effect_of<'s>(
    skills: &'s SkillSetup<'_>,
    effect: &'s ActiveEffect,
    grade: Grade,
    gem_globals: &'s [Modifier],
) -> Effect<'s> {
    let group = skills.groups().get(effect.group);
    let instance = group.and_then(|group| group.gems.get(effect.gem));
    let gem = instance.and_then(|gem| gem.gem);
    Effect {
        skill: &effect.skill,
        stat_set: effect.stat_set,
        grade,
        gem,
        slot: gem.and(group.and_then(|group| group.slot.as_deref())),
        gem_globals,
        source: instance.map(|gem| GemSource {
            level: gem.level,
            quality: gem.quality,
            corrupted: gem.corrupted,
            corrupt_level: gem.corrupt_level,
            from_tree: gem.from_tree,
            stage_count: gem.skill_stage_count,
        }),
        inherited: false,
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
