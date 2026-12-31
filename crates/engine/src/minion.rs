//! A skill's minion as setup creates it, PoB's `activeSkill.minion` (design note 0028 §3).

use tc_build::MinionStatSets;
use tc_core::model::Modifier;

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
        self.id.len() + self.weapon.heap_bytes() + mods + stat_sets
    }
}
