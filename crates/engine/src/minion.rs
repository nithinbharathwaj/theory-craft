//! A skill's minion as setup creates it, PoB's `activeSkill.minion` (design note 0028 §3).

use tc_build::MinionStatSets;
use tc_core::model::{Modifier, SkillTypeId};
use tc_moddb::SkillCfg;

use crate::WeaponSource;

/// A skill's minion: its type, level and weapon, the mods each of its skills' mod lists takes,
/// and the saved choices of its main skill and its skills' stat sets.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct MinionSpec {
    /// The minion's id in the minion data, PoB's `minion.type`.
    pub id: Box<str>,
    /// The minion's level, 1 to 100, which is also the actor level of its skills.
    pub level: u32,
    /// The weapon the minion attacks with, PoB's `minion.weaponData1`.
    pub weapon: WeaponSource,
    /// PoB's `minion.hiddenDamageFixup`: 0 except for a spectre or a companion, whose fixup is
    /// `round(ally damage / monster damage × SpectreBeastDamageFixup, 2) − 1` at its level and
    /// may be negative.
    pub hidden_damage_fixup: f64,
    /// The damage multiplier of the minion's data, which each of its skills' mod lists takes.
    pub skill_mods: Box<[Modifier]>,
    /// The saved main skill of the minion, PoB's `skillMinionSkill`, as saved.
    pub main_skill: Option<f64>,
    pub(crate) stat_sets: MinionStatSets,
    pub(crate) summoner: SummoningSkill,
}

/// The skill that summons the minion as its minion skills read it: its name, PoB's
/// `summonSkillName`, and its skill cfg with whether that holds the `GemCorrupted` condition.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct SummoningSkill {
    pub(crate) name: Box<str>,
    pub(crate) cfg: SkillCfg,
    pub(crate) gem_corrupted: bool,
    pub(crate) skill_types: Box<[SkillTypeId]>,
    pub(crate) minion_skill_types: Box<[SkillTypeId]>,
}

impl SummoningSkill {
    /// The bytes the summoner holds on the heap, about 32 per set entry.
    fn heap_bytes(&self) -> usize {
        let names = [&self.cfg.name, &self.cfg.summon_name, &self.cfg.id];
        let names: usize = names
            .iter()
            .filter_map(|name| name.as_ref())
            .map(|n| n.len())
            .sum();
        let gem = self.cfg.gem.as_ref().map_or(0, |gem| {
            let flags = gem.base_flags.as_ref().map_or(0, |flags| flags.len());
            gem.name.len() + (gem.tags.len() + flags) * 32
        });
        let types = self.skill_types.len() + self.minion_skill_types.len();
        let sets = self.cfg.types.len() + self.cfg.base_flags.len() + types;
        self.name.len() + names + gem + sets * 32
    }
}

impl MinionSpec {
    /// The stat set index saved for the minion's skill at `skill`, from 1, else 1.
    #[must_use]
    pub fn stat_set(&self, skill: usize) -> f64 {
        u32::try_from(skill)
            .ok()
            .and_then(|skill| self.stat_sets.get(f64::from(skill)))
            .unwrap_or(1.0)
    }

    /// The bytes the minion holds on the heap.
    pub(crate) fn heap_bytes(&self) -> usize {
        let mods: usize = (self.skill_mods.iter())
            .map(|m| size_of::<Modifier>() + m.heap_bytes())
            .sum();
        let stat_sets = self.stat_sets.len() * 4 * size_of::<f64>();
        self.id.len() + self.weapon.heap_bytes() + mods + stat_sets + self.summoner.heap_bytes()
    }
}
