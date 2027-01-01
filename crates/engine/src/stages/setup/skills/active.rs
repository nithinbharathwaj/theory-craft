//! The active effects of the processed socket groups, the main skill among them and the virtuous
//! mote counts.

// Behaviour reference: src/Modules/CalcSetup.lua calcs.initEnv (lines 1905-1906, 2307-2390,
// 2436-2485, 2491-2516, 2546-2562, 2564-2576, 2597-2608, 2666-2669) @ 868135ae. No skill in the
// data has `hideFromSideBar`, so that test is left out.
// Behaviour reference: src/Modules/CalcActiveSkill.lua calcs.resolveStatSetIndex (lines 142-150),
// src/Modules/CalcSetup.lua calcs.initEnv (lines 2489-2493) @ 60e8e7c4

use std::sync::Arc;
use tc_core::RequestBudget;
use tc_core::budget::Counter;

use tc_data::Skill;

use super::supports::{Candidate, best_supports, filter_contexts, support_level};
use super::{GemInstance, Group, SkillRecords, Unsupported, lua_eq, position};
use crate::CalcError;

/// An active effect: a skill of an enabled gem in a processed group, as PoB's `activeEffect`.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct ActiveEffect {
    /// The index of its group in [`SkillSetup::groups`](super::SkillSetup::groups).
    pub group: usize,
    /// The index of its gem in the group.
    pub gem: usize,
    /// The skill.
    pub skill: Arc<Skill>,
    /// The gem level plus its corruption level, at least 1.
    pub level: f64,
    /// The gem quality.
    pub quality: f64,
    /// The index of the skill's stat set, from 1.
    pub stat_set: f64,
    /// Whether its gem's granted effect is a support, `gemData.grantedEffect.support`.
    pub from_support_gem: bool,
}

/// A support effect: a support skill of an enabled gem in a processed group, as PoB's
/// `supportEffect` before gem properties apply.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct SupportEffect {
    /// The index of its group in [`SkillSetup::groups`](super::SkillSetup::groups).
    pub group: usize,
    /// The index of its gem in the group.
    pub gem: usize,
    /// The support skill.
    pub skill: Arc<Skill>,
    /// The gem level, without its corruption level.
    pub level: f64,
    /// The gem quality.
    pub quality: f64,
}

/// The virtuous mote skill counts by attribute, PoB's `StrengthMoteSkillCount` and its kin.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct MoteCounts {
    /// `StrengthMoteSkillCount`.
    pub strength: f64,
    /// `DexterityMoteSkillCount`.
    pub dexterity: f64,
    /// `IntelligenceMoteSkillCount`.
    pub intelligence: f64,
}

impl Default for MoteCounts {
    fn default() -> Self {
        Self {
            strength: 3.0,
            dexterity: 3.0,
            intelligence: 3.0,
        }
    }
}

/// What the processed groups yield.
pub(super) struct Active {
    pub(super) effects: Vec<ActiveEffect>,
    pub(super) supports: Vec<SupportEffect>,
    pub(super) main_skill: Option<usize>,
    pub(super) motes: MoteCounts,
    /// Whether an enabled group uses the third weapon set, not the env's, which PoB builds a
    /// context for only when the player has a third set (`AdditionalWeaponSet`).
    pub(super) third_set_contexts: bool,
}

/// The active item set's weapon set and the env's.
#[derive(Clone, Copy)]
pub(super) struct Sets {
    pub(super) active: f64,
    pub(super) env: f64,
}

/// Creates the active effects of the groups `initEnv` processes, the main group (`main`, as Lua
/// indexes it) or an enabled one, picks the main skill and counts the motes; notes the
/// mechanics the groups use that the engine does not model.
pub(super) fn activate(
    groups: &[Group<'_>],
    main: f64,
    sets: Sets,
    records: &mut SkillRecords<'_>,
    unsupported: &mut Unsupported,
    budget: &mut RequestBudget,
) -> Result<Active, CalcError> {
    let main = position(main, groups.len());
    let mut active = Active {
        effects: Vec::new(),
        supports: Vec::new(),
        main_skill: None,
        motes: MoteCounts::default(),
        third_set_contexts: false,
    };
    for (index, group) in groups.iter().enumerate() {
        diagnose(group, sets, unsupported);
        active.third_set_contexts |= uses_third_set(group, sets);
        if Some(index) != main && !group.enabled {
            continue;
        }
        let first = active.effects.len();
        let first_support = active.supports.len();
        for (gem_index, gem) in group.gems.iter().enumerate() {
            budget.charge_iter(Counter::Iterations, 1)?;
            let effects = effects(gem, records, budget)?;
            let from_support_gem = granted_support(gem, &effects);
            let mut counted = false;
            for (skill_index, skill) in effects.into_iter().enumerate() {
                let global = gem.enable_global.get(skill_index).copied().unwrap_or(false);
                if skill.support
                    || skill.stat_sets.is_empty()
                    || (skill.has_global_effect && !global)
                {
                    if skill.support {
                        active.supports.push(SupportEffect {
                            group: index,
                            gem: gem_index,
                            level: gem.level,
                            quality: gem.quality,
                            skill,
                        });
                    }
                    continue;
                }
                if !counted && !gem.from_tree && !gem.from_item {
                    counted = true;
                    count_motes(gem, &mut active.motes);
                }
                let saved = gem.stat_sets.iter().find(|(id, _)| **id == *skill.id);
                active.effects.push(ActiveEffect {
                    group: index,
                    gem: gem_index,
                    level: (gem.level + gem.corrupt_level).max(1.0),
                    quality: gem.quality,
                    stat_set: stat_set_index(&skill, saved.map(|(_, set)| *set)),
                    skill,
                    from_support_gem,
                });
            }
        }
        let applied = applied_supports(groups, &active.supports, first_support, unsupported);
        let applied = if group.no_supports {
            Vec::new()
        } else {
            applied
        };
        let effects = active.effects.len() - first;
        let work = (applied.len() + 1).saturating_pow(2);
        budget.charge_iter(Counter::Iterations, effects.saturating_mul(work))?;
        filter_contexts(
            &mut active.effects,
            first,
            &active.supports,
            &applied,
            unsupported,
        );
        if Some(index) == main {
            let count = active.effects.len() - first;
            let chosen = group
                .main_active_skill
                .min(u32::try_from(count).map_or(f64::MAX, f64::from));
            active.main_skill = position(chosen, count).map(|at| first + at);
        }
    }
    Ok(active)
}

/// `calcs.resolveStatSetIndex`: the saved index if the skill has a stat set there, else 1.
fn stat_set_index(skill: &Skill, saved: Option<f64>) -> f64 {
    let count = u32::try_from(skill.stat_sets.len()).map_or(f64::MAX, f64::from);
    saved
        .filter(|index| index.fract() == 0.0 && (1.0..=count).contains(index))
        .unwrap_or(1.0)
}

/// The skills an enabled gem grants: its gem's `grantedEffectList`, else its own skill.
fn effects(
    gem: &GemInstance<'_>,
    records: &mut SkillRecords<'_>,
    budget: &mut RequestBudget,
) -> Result<Vec<Arc<Skill>>, CalcError> {
    if !gem.enabled {
        return Ok(Vec::new());
    }
    let Some(gem_data) = gem.gem else {
        return Ok(gem.skill.iter().cloned().collect());
    };
    let mut skills = Vec::with_capacity(gem_data.skills.len());
    for id in &gem_data.skills {
        if let Some(skill) = records.skill(id, budget)? {
            skills.push(skill);
        }
    }
    Ok(skills)
}

/// Whether the granted effect of `gem`'s gem data, among its decoded `effects`, is a support.
fn granted_support(gem: &GemInstance<'_>, effects: &[Arc<Skill>]) -> bool {
    gem.gem.is_some_and(|data| {
        (effects.iter()).any(|skill| skill.support && *skill.id == *data.granted_effect)
    })
}

/// Adds a gem's motes: 2 to its one required attribute, else 1 to each.
fn count_motes(gem: &GemInstance<'_>, motes: &mut MoteCounts) {
    let Some(gem) = gem.gem else {
        return;
    };
    let required = &gem.requirements;
    let attributes = [
        (required.strength, &mut motes.strength),
        (required.dexterity, &mut motes.dexterity),
        (required.intelligence, &mut motes.intelligence),
    ];
    let count = attributes.iter().filter(|(value, _)| *value > 0).count();
    let value = if count == 1 { 2.0 } else { 1.0 };
    for (requirement, total) in attributes {
        if requirement > 0 {
            *total += value;
        }
    }
}

/// The best supports of the group whose support effects are `supports[first..]`, at their
/// levels without gem properties, as indices into `supports`.
fn applied_supports(
    groups: &[Group<'_>],
    supports: &[SupportEffect],
    first: usize,
    unsupported: &mut Unsupported,
) -> Vec<usize> {
    let group = supports.get(first..).unwrap_or_default();
    let candidates: Vec<_> = group
        .iter()
        .map(|support| Candidate {
            skill: &support.skill,
            level: support_level(support, groups, support.level, unsupported),
            quality: support.quality,
        })
        .collect();
    let best = best_supports(&candidates).applied;
    best.into_iter().map(|at| first + at).collect()
}

/// Notes the per-group mechanics: Energy Blade and a group used in another weapon set that
/// `GetWeaponSetCount` counts, which is 3 when the active item set uses the third set, else 2
/// unless the player has `AdditionalWeaponSet`.
fn diagnose(group: &Group<'_>, sets: Sets, unsupported: &mut Unsupported) {
    let skills = group
        .gems
        .iter()
        .filter(|gem| gem.enabled)
        .filter_map(|gem| gem.skill.as_ref());
    for skill in skills {
        if group.enabled && !skill.support && &*skill.name == "Energy Blade" {
            unsupported.add("skills.energy_blade");
        }
    }
    let count = if lua_eq(sets.active, 3.0) { 3.0 } else { 2.0 };
    if let Some(used) = other_set(group, sets)
        && used <= count
    {
        unsupported.add("skills.weapon_set_contexts");
    }
}

/// The weapon set an enabled group is used in, if it is not the env's.
fn other_set(group: &Group<'_>, sets: Sets) -> Option<f64> {
    let used = group.weapon_set(sets.active);
    (group.enabled && !lua_eq(used, sets.env)).then_some(used)
}

/// Whether the group is used in the third weapon set, not the env's, while the active item set
/// uses another: PoB counts the third set only with `AdditionalWeaponSet`.
fn uses_third_set(group: &Group<'_>, sets: Sets) -> bool {
    other_set(group, sets).is_some_and(|used| used > 2.0 && used <= 3.0)
        && !lua_eq(sets.active, 3.0)
}
