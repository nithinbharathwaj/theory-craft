//! The skills section: the active skill set's socket groups and their gems.

use std::collections::BTreeMap;

use tc_core::RequestBudget;
use tc_core::budget::{Counter, reserve_btree_entry};

use super::{attr, elements, lua_number, owned, reserve_items};
use crate::{BuildError, Element, Node};

/// The active skill set: its socket groups, and the groups PoB2 keeps aside for granted skills
/// that are gone.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct Skills {
    /// The socket groups, in order.
    pub groups: Vec<SocketGroup>,
    /// The groups saved as `removed`, by the source, slot and skill id they were granted for.
    pub removed: BTreeMap<RemovedKey, SocketGroup>,
}

/// The key of a removed group: its `removedSource`, `removedSlot` and `removedSkillId`, each
/// empty when absent.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RemovedKey {
    /// The source of the granted skill.
    pub source: String,
    /// The item slot of the granted skill.
    pub slot: String,
    /// The granted skill's id.
    pub skill_id: String,
}

/// A socket group as saved.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct SocketGroup {
    /// The label; an absent or blank one makes PoB2 label the group by its skills.
    pub label: Option<String>,
    /// Whether the group is enabled (`enabled`, or the older `active`).
    pub enabled: bool,
    /// Whether the group counts towards full DPS.
    pub include_in_full_dps: bool,
    /// What grants the group, such as `Tree:635` or `Default Attack`; none for a group the
    /// player made.
    pub source: Option<String>,
    /// The item slot of the group.
    pub slot: Option<String>,
    /// For weapon sets 1 to 3, whether the group may be used in it; `None` where nothing was
    /// saved, which PoB2 treats as allowed.
    pub weapon_sets: [Option<bool>; 3],
    /// The index of the group's main skill among its active skills, from 1.
    pub main_active_skill: f64,
    /// The gems, in order.
    pub gems: Vec<SavedGem>,
}

/// A gem of a socket group as saved. Ids are kept as saved; resolving them is the engine's.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct SavedGem {
    /// The gem's game id, PoB2's `gemId`.
    pub gem_id: Option<String>,
    /// The variant of the gem, PoB2's `variantId`.
    pub variant_id: Option<String>,
    /// The id of the skill the gem grants, read only for a gem without a game id.
    pub skill_id: Option<String>,
    /// The name the gem was saved with, as saved.
    pub name_spec: String,
    /// The gem level; `None` where Lua reads nil.
    pub level: Option<f64>,
    /// The gem quality; `None` where Lua reads nil.
    pub quality: Option<f64>,
    /// Whether the gem is enabled.
    pub enabled: bool,
    /// Whether the gem's first and second skills apply their global effects.
    pub enable_global: [bool; 2],
    /// The number of copies, PoB2's `count`.
    pub count: f64,
    /// Whether the gem is corrupted.
    pub corrupted: bool,
    /// The level the corruption adds.
    pub corrupt_level: f64,
    /// The stat set chosen for each of the gem's skills, by skill id.
    pub stat_sets: BTreeMap<String, f64>,
    /// The skill part chosen, PoB2's `skillPart`; the group's own wins for its first gem.
    pub skill_part: Option<f64>,
    /// The stage count chosen for a skill with stages, PoB2's `skillStageCount`.
    pub skill_stage_count: Option<f64>,
    /// The minion chosen, PoB2's `skillMinion`, as saved.
    pub skill_minion: Option<String>,
    /// The minion's main skill, PoB2's `skillMinionSkill`.
    pub skill_minion_skill: Option<f64>,
    /// The item set the minion uses, PoB2's `skillMinionItemSet`.
    pub skill_minion_item_set: Option<f64>,
    /// The stat set chosen for each minion skill, by the gem skill id it belongs to.
    pub skill_minion_skill_stat_set_index_lookup: BTreeMap<String, MinionStatSets>,
}

/// The stat set index chosen for each minion skill index, keyed as a Lua table keys numbers:
/// `1` and `1.0` are one key, as are `-0` and `0`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MinionStatSets(BTreeMap<u64, f64>);

impl MinionStatSets {
    /// The stat set index saved for minion skill `skill`.
    #[must_use]
    pub fn get(&self, skill: f64) -> Option<f64> {
        self.0.get(&key(skill)).copied()
    }

    /// How many minion skills have a stat set saved.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether no minion skill has a stat set saved.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The `(skill index, stat set index)` pairs, in no meaningful order.
    pub fn iter(&self) -> impl Iterator<Item = (f64, f64)> + '_ {
        self.0
            .iter()
            .map(|(&skill, &stat_set)| (f64::from_bits(skill), stat_set))
    }
}

/// Reads the active skill set of a `Skills` section. A `Skill` outside a `SkillSet` belongs to
/// set 1, and a set id that is repeated replaces the earlier set. The set `activeSkillSet` names
/// is active if it exists, else the first set loaded.
// Behaviour reference: src/Classes/SkillsTab.lua Load (lines 420-468), CreateSkillSet,
// SetActiveSkillSet (lines 1804-1879) @ 868135ae
pub(super) fn active_skill_set(
    skills: &Element,
    budget: &mut RequestBudget,
) -> Result<Skills, BuildError> {
    budget.charge_iter(Counter::Iterations, skills.children.len())?;
    let mut sets: BTreeMap<u64, Skills> = BTreeMap::new();
    let mut first = None;
    for child in elements(skills) {
        let (id, set_children) = match child.name.as_str() {
            // PoB2 creates set 1 for a `Skill` only while no set exists, and fails on one that
            // follows other sets but no set 1.
            "Skill" if first.is_some() && !sets.contains_key(&1.0_f64.to_bits()) => {
                return Err(BuildError::Unsupported {
                    feature: "skill outside a skill set, after the sets",
                });
            }
            "Skill" => (1.0, None),
            "SkillSet" => {
                let id = lua_number(attr(child, "id"))
                    .filter(|id| !id.is_nan())
                    .ok_or(BuildError::Unsupported {
                        feature: "skill set without a number id",
                    })?;
                (id + 0.0, Some(child))
            }
            _ => continue,
        };
        let key = id.to_bits();
        first.get_or_insert(key);
        if set_children.is_some() || !sets.contains_key(&key) {
            reserve_btree_entry::<u64, Skills>(budget)?;
            sets.insert(key, Skills::default());
        }
        let Some(set) = sets.get_mut(&key) else {
            continue;
        };
        match set_children {
            Some(element) => {
                budget.charge_iter(Counter::Iterations, element.children.len())?;
                for skill in elements(element) {
                    load_skill(skill, set, budget)?;
                }
            }
            None => load_skill(child, set, budget)?,
        }
    }
    let requested = lua_number(attr(skills, "activeSkillSet")).unwrap_or(1.0) + 0.0;
    let active = sets
        .contains_key(&requested.to_bits())
        .then_some(requested.to_bits())
        .or(first);
    Ok(active.and_then(|key| sets.remove(&key)).unwrap_or_default())
}

/// Reads a `Skill` element into `set`; other elements are skipped.
// Behaviour reference: src/Classes/SkillsTab.lua LoadSkill (lines 301-418) @ 868135ae
fn load_skill(
    skill: &Element,
    set: &mut Skills,
    budget: &mut RequestBudget,
) -> Result<(), BuildError> {
    if skill.name != "Skill" {
        return Ok(());
    }
    let flag = |name| attr(skill, name).map(|value| value == "true");
    let set3 = match flag("set3") {
        Some(set3) => Some(set3),
        None if flag("set1") == Some(false) || flag("set2") == Some(false) => Some(false),
        None => None,
    };
    let mut gems = Vec::new();
    budget.charge_iter(Counter::Iterations, skill.children.len())?;
    for gem in elements(skill) {
        reserve_items(&mut gems, 1, budget)?;
        gems.push(saved_gem(gem, budget)?);
    }
    if let (Some(part), Some(first)) = (attr(skill, "skillPart"), gems.first_mut()) {
        first.skill_part = lua_number(Some(part));
    }
    let group = SocketGroup {
        label: text(skill, "label", budget)?,
        enabled: flag("active") == Some(true) || flag("enabled") == Some(true),
        include_in_full_dps: flag("includeInFullDPS") == Some(true),
        source: text(skill, "source", budget)?,
        slot: text(skill, "slot", budget)?,
        weapon_sets: [flag("set1"), flag("set2"), set3],
        main_active_skill: lua_number(attr(skill, "mainActiveSkill")).unwrap_or(1.0),
        gems,
    };
    if flag("removed") == Some(true) {
        let key = RemovedKey {
            source: text(skill, "removedSource", budget)?.unwrap_or_default(),
            slot: text(skill, "removedSlot", budget)?.unwrap_or_default(),
            skill_id: text(skill, "removedSkillId", budget)?.unwrap_or_default(),
        };
        reserve_btree_entry::<RemovedKey, SocketGroup>(budget)?;
        set.removed.insert(key, group);
    } else {
        reserve_items(&mut set.groups, 1, budget)?;
        set.groups.push(group);
    }
    Ok(())
}

/// Reads a gem, any child element of a `Skill`, as `LoadSkill` does. `statSetIndex` is read and
/// then replaced at the pin, so only `StatSetIndex` children choose stat sets.
// Behaviour reference: src/Classes/SkillsTab.lua LoadSkill (lines 324-404) @ 60e8e7c4
fn saved_gem(gem: &Element, budget: &mut RequestBudget) -> Result<SavedGem, BuildError> {
    let gem_id = text(gem, "gemId", budget)?;
    let skill_id = match gem_id {
        Some(_) => None,
        None => text(gem, "skillId", budget)?,
    };
    let mut stat_sets = BTreeMap::new();
    let mut minion_stat_sets = BTreeMap::new();
    budget.charge_iter(Counter::Iterations, gem.children.len())?;
    for child in elements(gem) {
        let Some(skill) = attr(child, "grantedEffect") else {
            continue;
        };
        match child.name.as_str() {
            "StatSetIndex" => match lua_number(attr(child, "index")) {
                Some(index) => {
                    reserve_btree_entry::<String, f64>(budget)?;
                    stat_sets.insert(owned(skill, budget)?, index);
                }
                None => {
                    stat_sets.remove(skill);
                }
            },
            "MinionSkillIndexLookup" => {
                let lookup = minion_lookup(child, budget)?;
                reserve_btree_entry::<String, MinionStatSets>(budget)?;
                minion_stat_sets.insert(owned(skill, budget)?, lookup);
            }
            _ => {}
        }
    }
    Ok(SavedGem {
        gem_id,
        variant_id: text(gem, "variantId", budget)?,
        skill_id,
        name_spec: text(gem, "nameSpec", budget)?.unwrap_or_default(),
        level: lua_number(attr(gem, "level")),
        quality: lua_number(attr(gem, "quality")),
        enabled: attr(gem, "enabled").is_none_or(|value| value == "true"),
        enable_global: [
            attr(gem, "enableGlobal1").is_none_or(|value| value == "true"),
            attr(gem, "enableGlobal2") == Some("true"),
        ],
        count: lua_number(attr(gem, "count")).unwrap_or(1.0),
        corrupted: attr(gem, "corrupted") == Some("true"),
        corrupt_level: lua_number(attr(gem, "corruptLevel")).unwrap_or(0.0),
        stat_sets,
        skill_part: lua_number(attr(gem, "skillPart")),
        skill_stage_count: lua_number(attr(gem, "skillStageCount")),
        skill_minion: text(gem, "skillMinion", budget)?,
        skill_minion_skill: lua_number(attr(gem, "skillMinionSkill")),
        skill_minion_item_set: lua_number(attr(gem, "skillMinionItemSet")),
        skill_minion_skill_stat_set_index_lookup: minion_stat_sets,
    })
}

/// Reads a `MinionSkillIndexLookup`: each child element maps its `skillIndex` to its
/// `statSetIndex`, a later one replacing an earlier one and a `statSetIndex` Lua reads as nil
/// removing it. PoB2 fails on text there and on a `skillIndex` Lua reads as nil or NaN.
// Behaviour reference: src/Classes/SkillsTab.lua LoadSkill § MinionSkillIndexLookup (lines 392-397) @ 60e8e7c4
fn minion_lookup(
    lookup: &Element,
    budget: &mut RequestBudget,
) -> Result<MinionStatSets, BuildError> {
    let mut stat_sets = BTreeMap::new();
    budget.charge_iter(Counter::Iterations, lookup.children.len())?;
    for child in &lookup.children {
        let Node::Element(map) = child else {
            return Err(BuildError::InvalidField {
                element: "MinionSkillIndexLookup",
                field: "text",
            });
        };
        let skill = lua_number(attr(map, "skillIndex"))
            .filter(|index| !index.is_nan())
            .ok_or(BuildError::InvalidField {
                element: "MinionSkillIndexMap",
                field: "skillIndex",
            })?;
        match lua_number(attr(map, "statSetIndex")) {
            Some(stat_set) => {
                reserve_btree_entry::<u64, f64>(budget)?;
                stat_sets.insert(key(skill), stat_set);
            }
            None => {
                stat_sets.remove(&key(skill));
            }
        }
    }
    Ok(MinionStatSets(stat_sets))
}

/// The map key of Lua table key `skill`: its bits once `-0` is `0`.
fn key(skill: f64) -> u64 {
    (skill + 0.0).to_bits()
}

/// An attribute's text, copied.
fn text(
    element: &Element,
    name: &str,
    budget: &mut RequestBudget,
) -> Result<Option<String>, BuildError> {
    attr(element, name)
        .map(|text| owned(text, budget))
        .transpose()
}
