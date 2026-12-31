//! An active skill as `createActiveSkill` and the start of `buildActiveSkillModList` leave it
//! (design note 0013 §4).

use std::collections::BTreeSet;

use tc_core::model::{KeywordFlags, LuaTable, ModFlags, Modifier, SkillTypeId};
use tc_data::{GameData, Gem, Skill};

use crate::{CalcError, SkillRef};

/// An active skill's flags, PoB's `skillFlags`: the names it holds as true.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SkillFlags(BTreeSet<Box<str>>);

impl SkillFlags {
    /// Whether the flag `name` is set.
    #[must_use]
    pub fn contains(&self, name: &str) -> bool {
        self.0.contains(name)
    }

    /// The flags set, ascending.
    pub fn iter(&self) -> impl Iterator<Item = &str> {
        self.0.iter().map(|name| &**name)
    }

    /// Sets the flag `name`.
    pub(crate) fn set(&mut self, name: &str) {
        if !self.0.contains(name) {
            self.0.insert(name.into());
        }
    }

    /// Clears the flag `name`.
    pub(crate) fn unset(&mut self, name: &str) {
        self.0.remove(name);
    }
}

impl<'a> FromIterator<&'a str> for SkillFlags {
    fn from_iter<I: IntoIterator<Item = &'a str>>(names: I) -> Self {
        let mut flags = Self::default();
        for name in names {
            flags.set(name);
        }
        flags
    }
}

/// Why PoB disables an active skill, its `disableReason`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum DisableReason {
    /// "This skill requires a Shield".
    RequiresShield,
    /// "Main Hand weapon is not usable with this skill".
    MainHand,
    /// "Off Hand weapon is not usable with this skill".
    OffHand,
    /// "Skills of this type are disabled": a `DisableSkill` mod without `EnableSkill`.
    Disabled,
}

/// An effect an active skill applies, PoB's `buffList` entry: the global effect mods that leave
/// its skill mod list.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct SkillBuff {
    /// The `GlobalEffect` tag's `effectType`, such as `Buff` or `Debuff`.
    pub effect_type: Box<str>,
    /// The tag's `effectName`, else the skill's name.
    pub name: Box<str>,
    /// The `GlobalEffect` tag of the mod that made the buff, whose fields configure it.
    pub tag: LuaTable,
    /// Whether that mod came from the active skill itself, PoB's `activeSkillBuff`.
    pub from_active_skill: bool,
    /// The buff's mods, a `BASE` or `INC` mod with the same parameters as an earlier one added
    /// into it.
    pub mods: Vec<Modifier>,
}

/// An active skill: its types, flags, the supports it takes and its weapon, mod and keyword
/// flags.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct ActiveSkill {
    /// The skill's id.
    pub id: Box<str>,
    /// The skill's types with those its supports add.
    pub types: Box<[SkillTypeId]>,
    /// The skill's flags; a disabled skill has only `disable`.
    pub flags: SkillFlags,
    /// The supports it takes, as indices into its effect's
    /// [`supports`](crate::EffectState::supports), in their order.
    pub supports: Box<[usize]>,
    /// The mod flags of the main hand's and the off hand's attacks, PoB's `weapon1Flags` and
    /// `weapon2Flags`.
    pub weapon_flags: [ModFlags; 2],
    /// The skill's mod flags, PoB's `skillModFlags`.
    pub mod_flags: ModFlags,
    /// The skill's keyword flags.
    pub keyword_flags: KeywordFlags,
    /// Why the skill is disabled, if it is.
    pub disabled: Option<DisableReason>,
    /// The skill in the state whose mod list is the skill mod list; a disabled skill's is
    /// empty.
    pub mod_list: SkillRef,
    /// The effects the skill applies, in the order their first mods were in its mod list.
    pub buffs: Box<[SkillBuff]>,
    /// The ailment the skill inflicts without a hit, PoB's `fakeHitAilment`.
    pub fake_hit_ailment: Option<Box<str>>,
    /// The skill's own attack time in milliseconds, `skillData.attackTime`.
    pub attack_time: Option<f64>,
    /// The time in seconds the skill adds to its weapon's attack time,
    /// `skillData.additionalAttackTime`.
    pub additional_attack_time: Option<f64>,
}

impl ActiveSkill {
    /// The bytes the record holds on the heap.
    pub(crate) fn heap_bytes(&self) -> usize {
        let flags: usize = self.flags.iter().map(|name| name.len() + 32).sum();
        let buffs: usize = (self.buffs.iter())
            .map(|buff| {
                let mods = buff
                    .mods
                    .iter()
                    .map(|m| size_of::<Modifier>() + m.heap_bytes());
                size_of::<SkillBuff>()
                    + buff.name.len()
                    + buff.effect_type.len()
                    + mods.sum::<usize>()
            })
            .sum();
        buffs
            + self.fake_hit_ailment.as_deref().map_or(0, str::len)
            + self.id.len()
            + std::mem::size_of_val(&*self.types)
            + std::mem::size_of_val(&*self.supports)
            + flags
    }
}

/// The gem part of a skill cfg, `cfg.skillGem`: the gem's name, tags and the base flags of the
/// first stat set of its granted effect, which is `skill` when `skill` is that effect.
///
/// # Errors
///
/// [`CalcError::SkillData`] when the gem's granted effect record does not decode.
pub fn gem_cfg(data: &GameData, gem: &Gem, skill: &Skill) -> Result<tc_moddb::Gem, CalcError> {
    let mut of_gem = tc_moddb::Gem::default();
    of_gem.name = gem.name.clone();
    of_gem.tags = gem.tags.iter().cloned().collect();
    let primary = if *gem.granted_effect == *skill.id {
        None
    } else {
        data.skill(&gem.granted_effect)
            .map_err(CalcError::SkillData)?
    };
    let primary = primary.as_ref().unwrap_or(skill);
    of_gem.base_flags = primary
        .stat_sets
        .first()
        .map(|set| set.base_flags.iter().cloned().collect::<BTreeSet<_>>());
    Ok(of_gem)
}
