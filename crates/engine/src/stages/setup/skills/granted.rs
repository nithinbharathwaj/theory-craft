//! The socket groups of the skills that allocated tree nodes and equipped weapons grant.

// Behaviour reference: src/Modules/ItemTools.lua applyDisplaySkill, itemLib.getDefaultSkills
// (lines 67-118), src/Modules/CalcSetup.lua migrateLegacySlotSupports (lines 813-825),
// calcs.initEnv (lines 1988-2101, 2138-2151) @ 60e8e7c4
// Behaviour reference: src/Modules/CalcSetup.lua buildModListForNode § grantedSkills
// (lines 318-331), defaultAttackSlots and getCharacterMeleeSkillClass (lines 702-717),
// calcs.initEnv (lines 1889-2006, 2145-2166), getGrantedSkillLevel
// (lines 675-706), getNormalizedSkillLevel (lines 664-673), socketGroupHasGem (lines 789-798),
// getGrantedSkillGroupKey (lines 814-816), modDBHasThornsDamage's socket group half
// (lines 2094-2109), src/Classes/SkillsTab.lua IsSocketGroupInAllWeaponSets (lines 1438-1445)
// @ 868135ae

use std::collections::{BTreeMap, BTreeSet};

use tc_build::{RemovedKey, SocketGroup};
use tc_core::RequestBudget;
use tc_core::budget::Counter;
use tc_core::model::{ModName, ModValue, TableKey};
use tc_data::{GameData, Gem, NodeKind, Skill, SkillDisplay};

use super::gems::{GemInstance, gem_for_skill, valid_level};
use super::{
    AllocatedNode, Group, SkillRecords, THORNS_SOURCE, Unsupported, WEAPON_SETS, clamp_main,
    lua_eq, position,
};
use crate::CalcError;
use crate::stages::setup::gear::{DEFAULT_ATTACK_SLOTS, Wielded, slot_weapon_set};

/// What the granted groups read besides the groups.
pub(super) struct Context<'w> {
    /// The character level.
    pub(super) level: f64,
    /// The build's main socket group, as saved.
    pub(super) main: f64,
    /// The active item set's weapon set.
    pub(super) active: f64,
    /// The main-hand and off-hand item of each weapon set.
    pub(super) weapons: &'w [[Wielded<'w>; 2]; 3],
}

/// The source of the groups of default attacks.
pub(super) const DEFAULT_ATTACK_SOURCE: &str = "Default Attack";

/// A granted skill: an `ExtraSkill` mod of an allocated node's mod list, or a default attack
/// of a weapon set's weapons.
struct Grant<'d> {
    skill_id: Box<str>,
    no_supports: bool,
    source: Box<str>,
    origin: Origin<'d>,
    /// For a default attack an item shows, where older builds saved its group.
    legacy: Option<Legacy>,
}

/// Where older builds saved the group of a default attack an item's implicit line shows: as
/// granted by the item, in its slot, Parry as the two-handed variant.
struct Legacy {
    /// The item's `modSource`.
    source: Box<str>,
    /// The item's slot.
    slot: &'static str,
    /// The skill id the group was saved with besides the attack's own, for Parry.
    skill_id: Option<&'static str>,
}

/// The skill older builds parsed every Parry as.
const LEGACY_PARRY: &str = "ParrySwordTwoHandPlayer";

/// What grants a skill.
#[derive(Clone, Copy)]
enum Origin<'d> {
    /// An allocated node.
    Node,
    /// A weapon set's weapons, through the gem `gem`, for the group in the main-hand slot
    /// `slot` of weapon set `weapon_set`.
    DefaultAttack {
        gem: &'d Gem,
        slot: &'static str,
        weapon_set: f64,
    },
}

impl Grant<'_> {
    /// The item slot of the granted skill's group.
    fn slot(&self) -> Option<&'static str> {
        match self.origin {
            Origin::Node => None,
            Origin::DefaultAttack { slot, .. } => Some(slot),
        }
    }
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

/// Updates `groups` for the skills the nodes `allocated` grant, then the default attacks of each
/// weapon set, in order: each updates the group it matches, else a removed group cached for it,
/// else a new group; then every group with a source that no grant matched is dropped. Returns PoB's `mainSocketGroup` afterwards: the
/// saved one clamped to the saved groups, moved with its group if a group is kept.
pub(super) fn apply<'d>(
    groups: &mut Vec<Group<'d>>,
    removed: &BTreeMap<RemovedKey, SocketGroup>,
    allocated: &[AllocatedNode<'d>],
    records: &mut SkillRecords<'d>,
    cx: &Context<'_>,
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
    let slotted: Vec<(usize, Box<str>)> = entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| entry.group.source.is_none())
        .filter_map(|(index, entry)| Some((index, entry.group.slot.clone()?)))
        .collect();
    let mut migrated = BTreeSet::new();
    let mut all = grants(allocated, unsupported);
    all.extend(default_attacks(records, cx));
    for grant in all {
        budget.charge_iter(Counter::Iterations, entries.len().saturating_add(1))?;
        let skill = records.skill(&grant.skill_id, budget)?;
        let gem = match grant.origin {
            Origin::Node => gem_for_skill(records.data(), &grant.skill_id),
            Origin::DefaultAttack { gem, .. } => Some(gem),
        };
        let (Some(skill), Some(gem)) = (skill, gem) else {
            unsupported.add("skills.granted_unknown");
            continue;
        };
        let level = granted_level(&skill, gem.natural_max_level, cx.level);
        let (group, legacy) = find(&entries, &grant, &skill, level, cx.active);
        if let (Some(from), Some(into)) = (group, legacy) {
            if entries
                .get(into)
                .is_some_and(|entry| entry.group.source.is_some())
            {
                unsupported.add("skills.legacy_default_attack");
            }
            merge(&mut entries, from, into, budget)?;
        }
        let index = match legacy.or(group) {
            Some(index) => index,
            None => {
                let group = match cached(removed, &mut taken, &grant) {
                    Some(saved) => {
                        let mut group = Group::load(saved, records, unsupported, budget)?;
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
        let supports = match &grant.legacy {
            Some(legacy) => slot_supports(&entries, &slotted, legacy.slot, &mut migrated, budget)?,
            None => Vec::new(),
        };
        if let Some(entry) = entries.get_mut(index) {
            entry.marked = true;
            update(
                &mut entry.group,
                &grant,
                level,
                supports,
                records,
                unsupported,
                budget,
            )?;
        }
    }
    let new_main = keep(groups, entries, &migrated, unsupported);
    Ok(new_main.map_or(clamped, |at| u32::try_from(at).map_or(f64::MAX, f64::from)))
}

/// Takes the groups of `entries` out of the slots their supports moved from, reports the item
/// groups no grant took and the thorns group, and keeps in `groups` each group that did not
/// merge and has no source or a grant: the 1-based position of the main group, if kept.
fn keep<'d>(
    groups: &mut Vec<Group<'d>>,
    mut entries: Vec<Entry<'d>>,
    migrated: &BTreeSet<usize>,
    unsupported: &mut Unsupported,
) -> Option<usize> {
    for &index in migrated {
        if let Some(entry) = entries.get_mut(index) {
            entry.group.slot = None;
        }
    }
    let item_group = |entry: &Entry<'_>| {
        !entry.marked
            && entry
                .group
                .source
                .as_deref()
                .is_some_and(|source| source.starts_with("Item:"))
    };
    if entries.iter().any(item_group) {
        unsupported.add("skills.item_granted");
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
    new_main
}

/// The removed group cached for `grant`, unless an earlier grant took it.
fn cached<'r>(
    removed: &'r BTreeMap<RemovedKey, SocketGroup>,
    taken: &mut Vec<&'r RemovedKey>,
    grant: &Grant<'_>,
) -> Option<&'r SocketGroup> {
    let key = |source: &str, slot: &str, skill_id: &str| RemovedKey {
        source: source.to_owned(),
        slot: slot.to_owned(),
        skill_id: skill_id.to_owned(),
    };
    let mut keys = vec![key(
        &grant.source,
        grant.slot().unwrap_or_default(),
        &grant.skill_id,
    )];
    if let Some(legacy) = &grant.legacy {
        keys.push(key(&legacy.source, legacy.slot, &grant.skill_id));
        keys.extend(
            legacy
                .skill_id
                .map(|id| key(&legacy.source, legacy.slot, id)),
        );
    }
    let (key, saved) = keys.iter().find_map(|key| removed.get_key_value(key))?;
    if taken.contains(&key) {
        return None;
    }
    taken.push(key);
    Some(saved)
}

/// `migrateLegacySlotSupports`: the supports of the groups the player made in `slot`, which
/// [`apply`] then takes out of it.
fn slot_supports<'d>(
    entries: &[Entry<'d>],
    slotted: &[(usize, Box<str>)],
    slot: &str,
    migrated: &mut BTreeSet<usize>,
    budget: &mut RequestBudget,
) -> Result<Vec<GemInstance<'d>>, CalcError> {
    let mut supports = Vec::new();
    for &(index, _) in slotted.iter().filter(|(_, saved)| &**saved == slot) {
        let Some(entry) = entries.get(index) else {
            continue;
        };
        budget.charge_iter(Counter::Iterations, entry.group.gems.len())?;
        let gems = entry.group.gems.iter();
        let found = gems.filter(|gem| gem.skill.as_ref().is_some_and(|skill| skill.support));
        for gem in found {
            migrated.insert(index);
            supports.push(gem.clone());
        }
    }
    Ok(supports)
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
    let gems = missing(&target.group.gems, extra);
    target.group.gems.extend(gems);
    target.main |= was_main;
    Ok(())
}

/// The gems of `extra`, in order, that `socketGroupHasGem` finds neither in `held` nor earlier
/// in `extra`.
fn missing<'d>(held: &[GemInstance<'d>], extra: Vec<GemInstance<'d>>) -> Vec<GemInstance<'d>> {
    let new: Vec<bool> = {
        let mut keys = GemKeys::default();
        for gem in held {
            keys.insert(gem);
        }
        extra
            .iter()
            .map(|gem| {
                let new = !keys.contains(gem);
                keys.insert(gem);
                new
            })
            .collect()
    };
    extra
        .into_iter()
        .zip(new)
        .filter_map(|(gem, new)| new.then_some(gem))
        .collect()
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
fn grants<'d>(allocated: &[AllocatedNode<'_>], unsupported: &mut Unsupported) -> Vec<Grant<'d>> {
    let mut grants = Vec::new();
    for node in allocated {
        if node.node.kind == NodeKind::Keystone {
            continue;
        }
        for modifier in node.mods() {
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
                        origin: Origin::Node,
                        legacy: None,
                    });
                }
                _ => {}
            }
        }
    }
    grants
}

/// The default attacks of weapon sets 1 to `GetWeaponSetCount`, in order: for each, the gems
/// [`default_skills`] gives its main hand, in the main-hand slot, then its off hand, in the
/// off-hand slot, each that resolves. The count is 3 when the active item set uses the third
/// set, else 2; a third set that `AdditionalWeaponSet` adds is diagnosed by the stage.
fn default_attacks<'d>(records: &SkillRecords<'d>, cx: &Context<'_>) -> Vec<Grant<'d>> {
    let data = records.data();
    let count = weapon_set_count(cx.active);
    let sets = WEAPON_SETS
        .into_iter()
        .zip(DEFAULT_ATTACK_SLOTS)
        .zip(cx.weapons);
    let mut grants = Vec::new();
    for ((weapon_set, slots), held) in sets {
        if weapon_set > count {
            break;
        }
        let [main, off] = held;
        for (slot, gems) in slots.into_iter().zip(default_skills(data, held)) {
            let gems = gems.into_iter().flatten().filter_map(|id| data.gem(id));
            grants.extend(gems.map(|gem| {
                let shows = |item: &Wielded<'_>| {
                    item.display
                        .is_some_and(|(display, _)| display.gem.as_deref() == Some(&*gem.id))
                };
                let off_hand = shows(off);
                let item = if off_hand {
                    Some(off)
                } else {
                    shows(main).then_some(main)
                };
                let legacy = item
                    .and_then(|item| item.source.clone())
                    .map(|source| Legacy {
                        source,
                        slot: if off_hand { slots[1] } else { slot },
                        skill_id: (&*gem.name == "Parry").then_some(LEGACY_PARRY),
                    });
                Grant {
                    skill_id: gem.granted_effect.clone(),
                    no_supports: false,
                    source: DEFAULT_ATTACK_SOURCE.into(),
                    origin: Origin::DefaultAttack {
                        gem,
                        slot,
                        weapon_set,
                    },
                    legacy,
                }
            }));
        }
    }
    grants
}

/// The class `characterMeleeSkills` lists the skills of any class under.
const ANY_CLASS: &str = "Any";

/// `getDefaultSkills` of a weapon set's main-hand and off-hand items: the gem ids of each
/// hand's default attacks, `None` where the data has no gem. The main hand takes the skills of
/// its class with the off hand's, else with any class; the off hand those of its class with
/// any. The skills the items' implicit lines show then add to or take from them, and a
/// shield's replaces the off hand's.
fn default_skills<'d>(
    data: &'d GameData,
    [main, off]: &[Wielded<'d>; 2],
) -> [Vec<Option<&'d str>>; 2] {
    let skills = |main: &str, off: &str| {
        data.default_attacks(main, off).map(|attacks| {
            attacks
                .gems
                .iter()
                .map(Option::as_deref)
                .collect::<Vec<_>>()
        })
    };
    let mut main_skills = skills(main.class, off.class)
        .or_else(|| skills(main.class, ANY_CLASS))
        .unwrap_or_default();
    let mut off_skills = skills(ANY_CLASS, off.class).unwrap_or_default();
    if let Some((display, disabled)) = main.display
        && !display.off_hand_only
    {
        show(&mut main_skills, display, disabled);
    }
    if off.shield {
        match off.display {
            None | Some((_, true)) => off_skills.clear(),
            Some((display, false)) => {
                let gem = display.gem.as_deref();
                if off_skills.first() != Some(&gem) {
                    off_skills = vec![gem];
                }
            }
        }
    } else if let Some((display, disabled)) = off.display {
        let gem = display.gem.as_deref();
        if display.off_hand_only && display.from_weapon_pair && main_skills.contains(&gem) {
            show(&mut main_skills, display, disabled);
        } else {
            show(&mut off_skills, display, disabled);
        }
    }
    [main_skills, off_skills]
}

/// `applyDisplaySkill`: a disabled display's gem leaves `skills`, and an enabled one that no
/// weapon pair grants joins them.
fn show<'d>(skills: &mut Vec<Option<&'d str>>, display: &'d SkillDisplay, disabled: bool) {
    let Some(gem) = display.gem.as_deref() else {
        return;
    };
    if disabled {
        if let Some(index) = skills.iter().position(|&id| id == Some(gem)) {
            skills.remove(index);
        }
    } else if !display.from_weapon_pair {
        skills.push(Some(gem));
    }
}

/// Whether the third weapon set's weapons grant a default attack that only
/// `AdditionalWeaponSet` would add, the active item set using another set.
pub(super) fn third_set_attack(data: &GameData, cx: &Context<'_>) -> bool {
    !lua_eq(cx.active, 3.0)
        && default_skills(data, &cx.weapons[2])
            .iter()
            .flatten()
            .flatten()
            .any(|&id| data.gem(id).is_some())
}

/// `GetWeaponSetCount` without `AdditionalWeaponSet`: 3 when the active item set uses the
/// third set, else 2.
pub(super) fn weapon_set_count(active: f64) -> f64 {
    if lua_eq(active, 3.0) { 3.0 } else { 2.0 }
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

/// The group a grant updates, the last with its first skill, source and slot, and a legacy
/// group for it: the first group the player made for the same skill, not yet matched. For a
/// node, the legacy group's skill is one only the tree grants, at the granted level; for a
/// default attack, one that resolves, in every weapon set or in the attack's set when
/// `active` is the active item set's weapon set.
fn find(
    entries: &[Entry<'_>],
    grant: &Grant<'_>,
    skill: &Skill,
    level: f64,
    active: f64,
) -> (Option<usize>, Option<usize>) {
    let (mut group, mut legacy) = (None, None);
    for (index, entry) in entries.iter().enumerate() {
        let candidate = &entry.group;
        let Some(first) = candidate.gems.first() else {
            continue;
        };
        let first_id = first.skill_id.as_deref();
        if let Some(saved) = &grant.legacy
            && candidate.source.as_deref() == Some(&*saved.source)
            && candidate.slot.as_deref() == Some(saved.slot)
            && (saved.skill_id.is_some_and(|id| first_id == Some(id))
                || first_id == Some(&*grant.skill_id))
        {
            legacy = legacy.or(Some(index));
            continue;
        }
        if first_id != Some(&*grant.skill_id) {
            continue;
        }
        if candidate.source.as_deref() == Some(&*grant.source)
            && candidate.slot.as_deref() == grant.slot()
        {
            group = Some(index);
        } else if legacy.is_none() && !entry.marked && candidate.source.is_none() {
            let own = first.skill.as_ref();
            let takes_over = match grant.origin {
                Origin::Node => {
                    let matching = first.level.total_cmp(&level).is_eq()
                        || valid_level(skill, None, level)
                            .is_some_and(|normal| first.level.total_cmp(&normal).is_eq());
                    matching && own.is_some_and(|own| own.from_tree)
                }
                Origin::DefaultAttack { weapon_set, .. } => {
                    let in_set = in_all_sets(candidate, active)
                        || lua_eq(candidate.weapon_set(active), weapon_set);
                    in_set && own.is_some()
                }
            };
            if takes_over {
                legacy = Some(index);
            }
        }
    }
    (group, legacy)
}

/// `IsSocketGroupInAllWeaponSets`: whether `group` may be used in each weapon set up to
/// [`weapon_set_count`].
fn in_all_sets(group: &Group<'_>, active: f64) -> bool {
    let count = weapon_set_count(active);
    WEAPON_SETS
        .into_iter()
        .zip(group.weapon_sets)
        .all(|(set, allowed)| set > count || allowed)
}

/// Sets the group and its first gem from the grant, then resolves its gems again and sets its
/// weapon sets, as `ProcessSocketGroup` does.
fn update<'d>(
    group: &mut Group<'d>,
    grant: &Grant<'_>,
    level: f64,
    supports: Vec<GemInstance<'d>>,
    records: &mut SkillRecords<'d>,
    unsupported: &mut Unsupported,
    budget: &mut RequestBudget,
) -> Result<(), CalcError> {
    group.source = Some(grant.source.clone());
    group.slot = grant.slot().map(Into::into);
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
            first.no_supports = grant.no_supports;
        }
        None => group.gems.push(fresh),
    }
    if let Some(first) = group.gems.first_mut() {
        first.from_tree = matches!(grant.origin, Origin::Node);
        first.from_item = !first.from_tree;
    }
    budget.charge_iter(Counter::Iterations, supports.len())?;
    let supports = missing(&group.gems, supports);
    group.gems.extend(supports);
    for gem in &mut group.gems {
        let level = gem.level;
        gem.process(records, Some(level), unsupported, budget)?;
    }
    group.weapon_sets = slot_sets(group.source.as_deref(), group.slot.as_deref())
        .unwrap_or_else(|| super::weapon_sets(group.weapon_sets.map(Some)));
    Ok(())
}

/// The weapon sets `ProcessSocketGroup` gives a default attack's group in a weapon slot: only
/// the slot's set.
pub(super) fn slot_sets(source: Option<&str>, slot: Option<&str>) -> Option<[bool; 3]> {
    if source != Some(DEFAULT_ATTACK_SOURCE) {
        return None;
    }
    let set = slot_weapon_set(slot?)?;
    Some(WEAPON_SETS.map(|number| lua_eq(number, set)))
}
