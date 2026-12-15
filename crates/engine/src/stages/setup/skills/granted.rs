//! The socket groups of the skills that allocated tree nodes grant.

// Behaviour reference: src/Modules/CalcSetup.lua buildModListForNode § grantedSkills
// (lines 318-331), calcs.initEnv (lines 1889-2006, 2145-2166), getGrantedSkillLevel
// (lines 675-706), getNormalizedSkillLevel (lines 664-673), socketGroupHasGem (lines 789-798),
// getGrantedSkillGroupKey (lines 814-816), modDBHasThornsDamage's socket group half
// (lines 2094-2109) @ 868135ae

use std::collections::{BTreeMap, BTreeSet};

use tc_build::{RemovedKey, SocketGroup};
use tc_core::RequestBudget;
use tc_core::budget::Counter;
use tc_core::model::{ModName, ModValue, TableKey};
use tc_data::{GameData, NodeKind, Skill};

use super::gems::{GemInstance, gem_for_skill, valid_level};
use super::{AllocatedNode, Group, THORNS_SOURCE, Unsupported, clamp_main, position, read_skill};
use crate::CalcError;

/// What the granted groups read besides the groups.
pub(super) struct Context<'d> {
    /// The game data.
    pub(super) data: &'d GameData,
    /// The character level.
    pub(super) level: f64,
    /// The build's main socket group, as saved.
    pub(super) main: f64,
}

/// A skill an allocated node grants: an `ExtraSkill` mod of its mod list.
struct Grant {
    skill_id: Box<str>,
    no_supports: bool,
    source: Box<str>,
}

/// A group while the grants are merged, as `initEnv`'s `markList` and `mergedGroups` see it.
struct Entry<'d> {
    group: Group<'d>,
    /// Whether a grant matched the group.
    marked: bool,
    /// Whether the group merged into a legacy group, which drops it.
    merged: bool,
    /// Whether the group is PoB's `mainGroup`.
    main: bool,
}

impl<'d> Entry<'d> {
    fn new(group: Group<'d>) -> Self {
        Self {
            group,
            marked: false,
            merged: false,
            main: false,
        }
    }
}

/// Updates `groups` for the skills the nodes `allocated` grant, in order: each updates the
/// group it matches, else a removed group cached for it, else a new group; then every group with
/// a source that no grant matched is dropped. Returns PoB's `mainSocketGroup` afterwards: the
/// saved one clamped to the saved groups, moved with its group if a group is kept.
pub(super) fn apply<'d>(
    groups: &mut Vec<Group<'d>>,
    removed: &BTreeMap<RemovedKey, SocketGroup>,
    allocated: &[AllocatedNode<'d>],
    cx: &Context<'d>,
    unsupported: &mut Unsupported,
    budget: &mut RequestBudget,
) -> Result<f64, CalcError> {
    let clamped = clamp_main(cx.main, groups.len());
    let main = position(clamped, groups.len());
    let mut entries: Vec<Entry<'d>> = groups.drain(..).map(Entry::new).collect();
    if let Some(entry) = main.and_then(|index| entries.get_mut(index)) {
        entry.main = true;
    }
    let mut taken: Vec<&RemovedKey> = Vec::new();
    for grant in grants(allocated, unsupported) {
        budget.charge_iter(Counter::Iterations, entries.len().saturating_add(1))?;
        let skill = read_skill(cx.data, &grant.skill_id, budget)?;
        let gem = gem_for_skill(cx.data, &grant.skill_id);
        let (Some(skill), Some(gem)) = (skill, gem) else {
            unsupported.add("skills.granted_unknown");
            continue;
        };
        let level = granted_level(&skill, gem.natural_max_level, cx.level);
        let (group, legacy) = find(&entries, &grant, &skill, level);
        if let (Some(from), Some(into)) = (group, legacy) {
            merge(&mut entries, from, into, budget)?;
        }
        let index = match legacy.or(group) {
            Some(index) => index,
            None => {
                let group = match cached(removed, &mut taken, &grant) {
                    Some(saved) => {
                        let mut group = Group::load(saved, cx.data, unsupported, budget)?;
                        let first = GemInstance::granted(&grant.skill_id, level, grant.no_supports);
                        group.gems.insert(0, first);
                        group
                    }
                    None => Group::granted(),
                };
                entries.push(Entry::new(group));
                entries.len() - 1
            }
        };
        if let Some(entry) = entries.get_mut(index) {
            entry.marked = true;
            update(
                &mut entry.group,
                &grant,
                level,
                cx.data,
                unsupported,
                budget,
            )?;
        }
    }
    if grant_thorns(&entries) {
        unsupported.add("skills.thorns");
    }
    let mut new_main = None;
    for entry in entries {
        if entry.merged || (entry.group.source.is_some() && !entry.marked) {
            continue;
        }
        groups.push(entry.group);
        if entry.main {
            new_main = Some(groups.len());
        }
    }
    Ok(new_main.map_or(clamped, |at| u32::try_from(at).map_or(f64::MAX, f64::from)))
}

/// The removed group cached for `grant`, unless an earlier grant took it.
fn cached<'r>(
    removed: &'r BTreeMap<RemovedKey, SocketGroup>,
    taken: &mut Vec<&'r RemovedKey>,
    grant: &Grant,
) -> Option<&'r SocketGroup> {
    let key = RemovedKey {
        source: grant.source.to_string(),
        slot: String::new(),
        skill_id: grant.skill_id.to_string(),
    };
    let (key, saved) = removed.get_key_value(&key)?;
    if taken.contains(&key) {
        return None;
    }
    taken.push(key);
    Some(saved)
}

/// Merges the group at `from` into the legacy group at `into`: the legacy group takes the gems
/// after the first that it lacks, and the main group role.
fn merge(
    entries: &mut [Entry<'_>],
    from: usize,
    into: usize,
    budget: &mut RequestBudget,
) -> Result<(), CalcError> {
    let Some(source) = entries.get_mut(from) else {
        return Ok(());
    };
    source.merged = true;
    let was_main = std::mem::take(&mut source.main);
    let extra = source.group.gems.get(1..).unwrap_or_default();
    budget.charge_iter(Counter::Iterations, extra.len())?;
    budget.reserve_bytes(extra.len().saturating_mul(size_of::<GemInstance<'_>>()))?;
    let extra = extra.to_vec();
    let Some(target) = entries.get_mut(into) else {
        return Ok(());
    };
    budget.charge_iter(Counter::Iterations, target.group.gems.len())?;
    let new: Vec<bool> = {
        let mut held = GemKeys::default();
        for gem in &target.group.gems {
            held.insert(gem);
        }
        extra
            .iter()
            .map(|gem| {
                let new = !held.contains(gem);
                held.insert(gem);
                new
            })
            .collect()
    };
    let gems = extra
        .into_iter()
        .zip(new)
        .filter_map(|(gem, new)| new.then_some(gem));
    target.group.gems.extend(gems);
    target.main |= was_main;
    Ok(())
}

/// The keys `socketGroupHasGem` matches a gem by, over the gems of a group: gem ids, skill ids,
/// and the names of the gems with neither. A gem resolved to its data holds PoB's `gemId`; the
/// name of a resolved gem is never blank and PoB reports a gem saved by a name it resolves.
#[derive(Default)]
struct GemKeys<'g> {
    gems: BTreeSet<&'g str>,
    skills: BTreeSet<&'g str>,
    names: BTreeSet<&'g str>,
}

impl<'g> GemKeys<'g> {
    /// Adds the keys of `gem`.
    fn insert(&mut self, gem: &'g GemInstance<'_>) {
        if let Some(data) = gem.gem {
            self.gems.insert(&data.id);
        }
        match &gem.skill_id {
            Some(id) => {
                self.skills.insert(id);
            }
            None if gem.gem.is_none() => {
                self.names.insert(&gem.name_spec);
            }
            None => {}
        }
    }

    /// `socketGroupHasGem`: whether a gem of the group has `gem`'s gem id, its skill id, or,
    /// for a gem with neither, its name.
    fn contains(&self, gem: &GemInstance<'_>) -> bool {
        match (gem.gem, gem.skill_id.as_deref()) {
            (None, None) => self.names.contains(&*gem.name_spec),
            (data, skill) => {
                data.is_some_and(|data| self.gems.contains(&*data.id))
                    || skill.is_some_and(|id| self.skills.contains(id))
            }
        }
    }
}

/// Whether an enabled gem of an enabled group, other than the thorns group, has a skill that
/// grants thorns damage, which makes PoB add the thorns group.
fn grant_thorns(entries: &[Entry<'_>]) -> bool {
    entries
        .iter()
        .filter(|entry| entry.group.enabled && entry.group.source.as_deref() != Some(THORNS_SOURCE))
        .flat_map(|entry| &entry.group.gems)
        .filter(|gem| gem.enabled)
        .filter_map(|gem| gem.skill.as_ref())
        .any(|skill| skill.grants_thorns_damage)
}

/// The grants of the allocated nodes, in merge order: each node's `ExtraSkill` mods not named
/// `Unknown`, with source `Tree:<node id>`; a keystone's lines name no skill. A node with
/// `CanExplode` gets the `Explode` group, which is not modelled.
fn grants(allocated: &[AllocatedNode<'_>], unsupported: &mut Unsupported) -> Vec<Grant> {
    let mut grants = Vec::new();
    for node in allocated {
        if node.node.kind == NodeKind::Keystone {
            continue;
        }
        for modifier in node.mods {
            let ModName::Stat(stat) = &modifier.name else {
                continue;
            };
            match stat.pob_name() {
                "CanExplode" => unsupported.add("skills.explode"),
                "ExtraSkill" => {
                    let ModValue::Table(table) = &modifier.value else {
                        continue;
                    };
                    let field = |name: &str| table.get(&TableKey::Str(name.into()));
                    let Some(ModValue::Str(skill_id)) = field("skillId") else {
                        continue;
                    };
                    if matches!(field("name"), Some(ModValue::Str(name)) if &**name == "Unknown") {
                        continue;
                    }
                    grants.push(Grant {
                        skill_id: skill_id.clone(),
                        no_supports: matches!(field("noSupports"), Some(ModValue::Bool(true))),
                        source: format!("Tree:{}", node.source.get()).into(),
                    });
                }
                _ => {}
            }
        }
    }
    grants
}

/// `getGrantedSkillLevel` without attributes: the highest level up to `max` whose requirement
/// the character meets, else the skill's lowest level, else 1.
fn granted_level(skill: &Skill, max: u32, character: f64) -> f64 {
    (1..=max)
        .rev()
        .find(|&level| {
            skill
                .levels
                .get(level)
                .and_then(|data| data.level_requirement)
                .is_some_and(|required| required <= character)
        })
        .or_else(|| skill.levels.iter().next().map(|(level, _)| level))
        .map_or(1.0, f64::from)
}

/// The group a grant updates, and a legacy group for it: a group the player made for the same
/// tree skill at the same level, not yet matched.
fn find(
    entries: &[Entry<'_>],
    grant: &Grant,
    skill: &Skill,
    level: f64,
) -> (Option<usize>, Option<usize>) {
    let (mut group, mut legacy) = (None, None);
    for (index, entry) in entries.iter().enumerate() {
        let candidate = &entry.group;
        let Some(first) = candidate.gems.first() else {
            continue;
        };
        if first.skill_id.as_deref() != Some(&*grant.skill_id) {
            continue;
        }
        if candidate.source.as_deref() == Some(&*grant.source) && candidate.slot.is_none() {
            group = Some(index);
        } else if legacy.is_none() && !entry.marked && candidate.source.is_none() {
            let matching = first.level.total_cmp(&level).is_eq()
                || valid_level(skill, None, level)
                    .is_some_and(|normal| first.level.total_cmp(&normal).is_eq());
            if matching && first.skill.as_ref().is_some_and(|own| own.from_tree) {
                legacy = Some(index);
            }
        }
    }
    (group, legacy)
}

/// Sets the group and its first gem from the grant, then resolves its gems again, as
/// `ProcessSocketGroup` does.
fn update<'d>(
    group: &mut Group<'d>,
    grant: &Grant,
    level: f64,
    data: &'d GameData,
    unsupported: &mut Unsupported,
    budget: &mut RequestBudget,
) -> Result<(), CalcError> {
    group.source = Some(grant.source.clone());
    group.slot = None;
    group.no_supports = grant.no_supports;
    let fresh = GemInstance::granted(&grant.skill_id, level, grant.no_supports);
    match group.gems.first_mut() {
        Some(first) => {
            first.gem = None;
            first.skill_id = fresh.skill_id;
            first.level = level;
            first.quality = 0.0;
            first.enabled = true;
            first.enable_global = [true, true];
            first.corrupt_level = 0.0;
            first.from_tree = true;
            first.no_supports = grant.no_supports;
        }
        None => group.gems.push(fresh),
    }
    for gem in &mut group.gems {
        let level = gem.level;
        gem.process(data, Some(level), unsupported, budget)?;
    }
    Ok(())
}
