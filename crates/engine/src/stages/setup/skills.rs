//! Skill setup: the env's socket groups, with their gems resolved and the groups that allocated
//! tree nodes grant, the env's main socket group and weapon set, the active effects and the main
//! skill (design note 0009 §4).

// Behaviour reference: src/Modules/CalcSetup.lua calcs.initEnv (lines 1079-1090, 1889-2182),
// src/Classes/SkillsTab.lua ProcessSocketGroup (lines 1396-1416), GetSocketGroupWeaponSet
// (lines 1425-1436) @ 868135ae

mod active;
mod buffs;
mod build;
mod construct;
mod flags;
mod gem_property;
mod gems;
mod granted;
mod instance_mods;
mod minion;
mod minion_skills;
mod mod_list;
mod records;
mod stage;
mod supports;

use tc_build::{Build, SocketGroup};
use tc_core::RequestBudget;
use tc_core::budget::Counter;
use tc_data::GameData;

pub use active::{ActiveEffect, MoteCounts, SupportEffect};
pub use gems::GemInstance;
pub(in crate::stages) use minion_skills::create_minion_skills;
pub(super) use stage::SkillsStage;

use self::records::SkillRecords;
use super::AllocatedNode;
use crate::CalcError;

/// A build's skill setup, resolved against the game data.
#[derive(Clone, Debug)]
pub struct SkillSetup<'d> {
    groups: Box<[Group<'d>]>,
    main_socket_group: f64,
    weapon_set: f64,
    active_set: f64,
    effects: Box<[ActiveEffect]>,
    supports: Box<[SupportEffect]>,
    main_skill: Option<usize>,
    motes: MoteCounts,
    unsupported: Box<[&'static str]>,
    third_set_contexts: bool,
    spectres: Box<[Box<str>]>,
    beasts: Box<[Box<str>]>,
    character_level: u32,
}

impl<'d> SkillSetup<'d> {
    /// The env's socket groups, in order: the saved ones, updated by the skills that tree nodes
    /// grant, then the groups created for them.
    #[must_use]
    pub fn groups(&self) -> &[Group<'d>] {
        &self.groups
    }

    /// PoB's `mainSocketGroup` after setup: an index into [`groups`](Self::groups) from 1, as
    /// Lua holds it, which may name no group.
    #[must_use]
    pub fn main_socket_group(&self) -> f64 {
        self.main_socket_group
    }

    /// The main socket group, if [`main_socket_group`](Self::main_socket_group) names one.
    #[must_use]
    pub fn main_group(&self) -> Option<&Group<'d>> {
        self.groups
            .get(position(self.main_socket_group, self.groups.len())?)
    }

    /// The env's weapon set, as Lua holds it: the active item set's, if the main group may be
    /// used in it, else the first of 1 to 3 the main group allows.
    #[must_use]
    pub fn weapon_set(&self) -> f64 {
        self.weapon_set
    }

    /// PoB's `usingSkillSet` of `group`: the active item set's weapon set if the group may be
    /// used in it, else the first it allows.
    #[must_use]
    pub fn group_weapon_set(&self, group: &Group<'_>) -> f64 {
        group.weapon_set(self.active_set)
    }

    /// PoB's `getSocketGroupOverride` for the group at `index` in [`groups`](Self::groups):
    /// that group as the main group, in its weapon set; `None` when there is no such group.
    #[must_use]
    pub fn group_override(&self, index: usize) -> Option<SetupOverride> {
        let group = self.groups.get(index)?;
        let main_group = u32::try_from(index.checked_add(1)?).ok().map(f64::from)?;
        Some(SetupOverride {
            main_group: Some(main_group),
            weapon_set: Some(self.group_weapon_set(group)),
        })
    }

    /// The active effects of the processed groups, in PoB's order.
    #[must_use]
    pub fn effects(&self) -> &[ActiveEffect] {
        &self.effects
    }

    /// The support effects of the processed groups, in PoB's order: by group, then gem, then the
    /// gem's effect list.
    #[must_use]
    pub fn supports(&self) -> &[SupportEffect] {
        &self.supports
    }

    /// The main skill: the main group's active effect its `mainActiveSkill` picks. `None` means
    /// PoB's default, the unarmed attack at level 1.
    #[must_use]
    pub fn main_skill(&self) -> Option<&ActiveEffect> {
        self.effects.get(self.main_skill?)
    }

    /// The virtuous mote skill counts.
    #[must_use]
    pub fn motes(&self) -> MoteCounts {
        self.motes
    }

    /// The skill mechanics the build uses that the engine does not model, as diagnostic
    /// mechanics (design note 0009 §5).
    #[must_use]
    pub fn unsupported(&self) -> &[&'static str] {
        &self.unsupported
    }
}

/// What a setup takes from its caller instead of the build, as PoB's `initEnv` override.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct SetupOverride {
    /// The main socket group, an index into the env's groups from 1, instead of the build's.
    pub main_group: Option<f64>,
    /// The env's weapon set, instead of the one the main group implies.
    pub weapon_set: Option<f64>,
}

/// A socket group as the env holds it.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Group<'d> {
    /// What grants the group, such as `Tree:635`; none for a group the player made.
    pub source: Option<Box<str>>,
    /// The item slot of the group.
    pub slot: Option<Box<str>>,
    /// Whether the group is enabled.
    pub enabled: bool,
    /// Whether the group counts towards full DPS.
    pub include_in_full_dps: bool,
    /// For weapon sets 1 to 3, whether the group may be used in it.
    pub weapon_sets: [bool; 3],
    /// The index of the group's main skill among its active skills, from 1.
    pub main_active_skill: f64,
    /// Whether the group's skills take no supports.
    pub no_supports: bool,
    /// The gems, in order.
    pub gems: Vec<GemInstance<'d>>,
}

impl<'d> Group<'d> {
    /// Loads a saved group as `LoadSkill` does, its gems resolved.
    fn load(
        saved: &SocketGroup,
        records: &mut SkillRecords<'d>,
        unsupported: &mut Unsupported,
        budget: &mut RequestBudget,
    ) -> Result<Self, CalcError> {
        budget.charge_iter(Counter::Iterations, saved.gems.len())?;
        let gems = saved
            .gems
            .iter()
            .map(|gem| GemInstance::load(gem, records, unsupported, budget))
            .collect::<Result<_, _>>()?;
        Ok(Self {
            source: saved.source.as_deref().map(Into::into),
            slot: saved.slot.as_deref().map(Into::into),
            enabled: saved.enabled,
            include_in_full_dps: saved.include_in_full_dps,
            weapon_sets: granted::slot_sets(saved.source.as_deref(), saved.slot.as_deref())
                .unwrap_or_else(|| weapon_sets(saved.weapon_sets)),
            main_active_skill: saved.main_active_skill,
            no_supports: false,
            gems,
        })
    }

    /// The group `initEnv` creates for a granted skill without one.
    fn granted() -> Self {
        Self {
            source: None,
            slot: None,
            enabled: true,
            include_in_full_dps: false,
            weapon_sets: [true; 3],
            main_active_skill: 1.0,
            no_supports: false,
            gems: Vec::new(),
        }
    }

    /// `GetSocketGroupWeaponSet`: `active` if the group allows it, else the first set it allows.
    /// A set other than 1 to 3 has no flag, so every group allows it.
    fn weapon_set(&self, active: f64) -> f64 {
        let allows = |set: f64| {
            WEAPON_SETS
                .iter()
                .zip(self.weapon_sets)
                .find(|&(&number, _)| lua_eq(number, set))
                .is_none_or(|(_, allowed)| allowed)
        };
        if allows(active) {
            return active;
        }
        WEAPON_SETS
            .into_iter()
            .find(|&set| allows(set))
            .unwrap_or(active)
    }
}

/// The weapon sets a group has a flag for.
const WEAPON_SETS: [f64; 3] = [1.0, 2.0, 3.0];

/// Lua's `==` on two numbers.
fn lua_eq(a: f64, b: f64) -> bool {
    a == b
}

/// The weapon sets `ProcessSocketGroup` leaves a group without a source item: each that is not
/// saved as false, or all three if none is left.
fn weapon_sets(saved: [Option<bool>; 3]) -> [bool; 3] {
    let sets = saved.map(|set| set != Some(false));
    if sets.contains(&true) {
        sets
    } else {
        [true; 3]
    }
}

/// The mechanics a resolution meets that the engine does not model, each once.
#[derive(Debug, Default)]
pub(super) struct Unsupported(Vec<&'static str>);

impl Unsupported {
    /// Notes `mechanic`.
    pub(super) fn add(&mut self, mechanic: &'static str) {
        if !self.0.contains(&mechanic) {
            self.0.push(mechanic);
        }
    }
}

/// What the skill setup reads of the equipped items.
pub(super) struct Equipped<'w> {
    /// The active item set's weapon set.
    pub(super) active: f64,
    /// The main-hand and off-hand class of each weapon set's items.
    pub(super) weapons: &'w [[&'w str; 2]; 3],
    /// Whether any item is equipped.
    pub(super) has_items: bool,
}

/// Resolves `build`'s skill setup against `data`, with the tree nodes `allocated` in the order
/// `initEnv` merges them, the items `equipped`, and the main group and weapon set
/// `setup_override` gives, charging `budget` for each group and gem.
///
/// # Errors
///
/// [`CalcError::SkillData`] when a skill record the build names does not decode;
/// [`CalcError::BudgetExceeded`].
pub fn resolve_skills<'d>(
    build: &Build,
    data: &'d GameData,
    allocated: &[AllocatedNode<'d>],
    equipped: &Equipped<'_>,
    setup_override: &SetupOverride,
    budget: &mut RequestBudget,
) -> Result<SkillSetup<'d>, CalcError> {
    let Equipped {
        active,
        weapons,
        has_items,
    } = *equipped;
    let mut unsupported = Unsupported::default();
    if has_items {
        unsupported.add("skills.item_granted");
    }
    let mut records = SkillRecords::new(data);
    let saved = &build.skills.groups;
    budget.charge_iter(Counter::Iterations, saved.len())?;
    if saved
        .iter()
        .any(|group| group.source.as_deref() == Some(THORNS_SOURCE))
    {
        unsupported.add("skills.thorns");
    }
    let mut groups = saved
        .iter()
        .map(|group| Group::load(group, &mut records, &mut unsupported, budget))
        .collect::<Result<Vec<_>, _>>()?;
    let level = f64::from(build.level.get());
    let main = granted::apply(
        &mut groups,
        &build.skills.removed,
        allocated,
        &mut records,
        &granted::Context {
            level,
            main: build.main_socket_group,
            active,
            weapons,
        },
        &mut unsupported,
        budget,
    )?;
    let main = clamp_main(setup_override.main_group.unwrap_or(main), groups.len());
    let weapon_set = setup_override.weapon_set.unwrap_or_else(|| {
        position(main, groups.len())
            .and_then(|index| groups.get(index))
            .map_or(active, |group| group.weapon_set(active))
    });
    let sets = active::Sets {
        active,
        env: weapon_set,
    };
    let found = active::activate(&groups, main, sets, &mut records, &mut unsupported, budget)?;
    let spectres = known_minions(&build.spectre_list, data, budget)?;
    let beasts = known_minions(&build.beast_list, data, budget)?;
    Ok(SkillSetup {
        groups: groups.into(),
        main_socket_group: main,
        weapon_set,
        active_set: active,
        effects: found.effects.into(),
        supports: found.supports.into(),
        main_skill: found.main_skill,
        motes: found.motes,
        unsupported: unsupported.0.into(),
        third_set_contexts: found.third_set_contexts,
        spectres,
        beasts,
        character_level: u32::from(build.level.get()),
    })
}

/// The saved minion ids the minion data has, in order, as `Load` keeps the build's spectre and
/// companion lists.
// Behaviour reference: src/Modules/Build.lua buildMode:Load § spectreList, beastList
// (lines 1155-1166) @ 868135ae
fn known_minions(
    saved: &[String],
    data: &GameData,
    budget: &mut RequestBudget,
) -> Result<Box<[Box<str>]>, CalcError> {
    budget.charge_iter(Counter::Iterations, saved.len())?;
    let known = || saved.iter().filter(|id| data.minion(id).is_some());
    budget.reserve_bytes(known().map(|id| id.len() + size_of::<Box<str>>()).sum())?;
    Ok(known().map(|id| id.as_str().into()).collect())
}

/// The source of the group PoB creates for thorns damage.
const THORNS_SOURCE: &str = "Thorns";

/// `m_min(m_max(#socketGroupList, 1), main)`.
fn clamp_main(main: f64, groups: usize) -> f64 {
    let count = u32::try_from(groups.max(1)).map_or(f64::MAX, f64::from);
    main.min(count)
}

/// The 0-based index of the group Lua's `list[value]` reaches in a list of `len`, if any.
fn position(value: f64, len: usize) -> Option<usize> {
    (1..=len)
        .find(|&n| u32::try_from(n).is_ok_and(|n| f64::from(n).total_cmp(&value).is_eq()))
        .map(|n| n - 1)
}
