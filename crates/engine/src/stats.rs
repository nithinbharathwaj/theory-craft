//! Typed calculation results, per actor.

use tc_core::budget::{BudgetExceeded, BudgetedMap, BudgetedVec, RequestBudget};
use tc_core::stats::{Hand, HandStat, OutFamily, OutStat, SkillDpsEntry};

/// One actor's calculated results: numbers and flags, the hand tables and the `SkillDPS` list.
///
/// Stages write it only through [`StageCtx`](crate::StageCtx), which checks each stat's family
/// against the stage's declared families. [`project`](Self::project) turns it into PoB's
/// output table.
#[derive(Debug, Default, PartialEq)]
pub struct StatStore {
    values: BudgetedMap<OutStat, f64>,
    flags: BudgetedMap<OutStat, bool>,
    hands: BudgetedMap<Hand, BudgetedMap<HandStat, f64>>,
    skill_dps: Option<BudgetedVec<SkillDpsEntry>>,
}

impl StatStore {
    /// The value of the number `stat`, if it has been written.
    #[must_use]
    pub fn get(&self, stat: OutStat) -> Option<f64> {
        self.values.get(&stat).copied()
    }

    /// The value of the flag `stat`, if it has been written.
    #[must_use]
    pub fn flag(&self, stat: OutStat) -> Option<bool> {
        self.flags.get(&stat).copied()
    }

    /// The value of `stat` in the table of `hand`, if it has been written.
    #[must_use]
    pub fn hand(&self, hand: Hand, stat: HandStat) -> Option<f64> {
        self.hands.get(&hand)?.get(&stat).copied()
    }

    /// Every written number and its value, in [`OutStat`] declaration order.
    pub fn iter(&self) -> impl Iterator<Item = (OutStat, f64)> + '_ {
        self.values.iter().map(|(stat, value)| (*stat, *value))
    }

    pub(crate) fn set(
        &mut self,
        stat: OutStat,
        value: f64,
        budget: &mut RequestBudget,
    ) -> Result<(), BudgetExceeded> {
        self.values.insert(stat, value, budget).map(drop)
    }

    pub(crate) fn set_flag(
        &mut self,
        stat: OutStat,
        value: bool,
        budget: &mut RequestBudget,
    ) -> Result<(), BudgetExceeded> {
        self.flags.insert(stat, value, budget).map(drop)
    }

    /// Adds the table of `hand`, empty until a stat is set in it; an existing table is kept.
    pub(crate) fn add_hand(
        &mut self,
        hand: Hand,
        budget: &mut RequestBudget,
    ) -> Result<(), BudgetExceeded> {
        if self.hands.get(&hand).is_none() {
            self.hands.insert(hand, BudgetedMap::new(), budget)?;
        }
        Ok(())
    }

    /// Sets `stat` in the table of `hand`, adding the table if needed.
    pub(crate) fn set_hand(
        &mut self,
        hand: Hand,
        stat: HandStat,
        value: f64,
        budget: &mut RequestBudget,
    ) -> Result<(), BudgetExceeded> {
        if let Some(table) = self.hands.get_mut(&hand) {
            return table.insert(stat, value, budget).map(drop);
        }
        let mut table = BudgetedMap::new();
        table.insert(stat, value, budget)?;
        self.hands.insert(hand, table, budget).map(drop)
    }

    /// Adds the `SkillDPS` list, empty until an entry is pushed; an existing list is kept.
    pub(crate) fn add_skill_dps(&mut self) -> &mut BudgetedVec<SkillDpsEntry> {
        self.skill_dps.get_or_insert_with(BudgetedVec::new)
    }

    pub(crate) fn push_skill_dps(
        &mut self,
        entry: SkillDpsEntry,
        budget: &mut RequestBudget,
    ) -> Result<(), BudgetExceeded> {
        budget.reserve_bytes(entry.heap_bytes())?;
        self.add_skill_dps().push(entry, budget)
    }

    /// Drops every value of `families`, and each hand table left empty.
    pub(crate) fn drop_families(&mut self, families: &[OutFamily]) {
        self.values
            .retain(|stat, _| !families.contains(&stat.family()));
        self.flags
            .retain(|stat, _| !families.contains(&stat.family()));
        self.hands.retain(|_, table| {
            table.retain(|stat, _| !families.contains(&stat.family()));
            !table.is_empty()
        });
        if families.contains(&SkillDpsEntry::FAMILY) {
            self.skill_dps = None;
        }
    }

    pub(crate) fn hands(&self) -> impl Iterator<Item = (Hand, &BudgetedMap<HandStat, f64>)> {
        self.hands.iter().map(|(hand, table)| (*hand, table))
    }

    pub(crate) fn flags(&self) -> impl Iterator<Item = (OutStat, bool)> + '_ {
        self.flags.iter().map(|(stat, value)| (*stat, *value))
    }

    pub(crate) fn skill_dps(&self) -> Option<&[SkillDpsEntry]> {
        self.skill_dps.as_ref().map(BudgetedVec::as_slice)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drop_families_keeps_other_families_and_drops_emptied_hand_tables() {
        let budget = &mut RequestBudget::default();
        let mut stats = StatStore::default();
        stats.set(OutStat::Life, 10.0, budget).unwrap();
        stats.set(OutStat::Accuracy, 5.0, budget).unwrap();
        let hit = HandStat::PhysicalHitAverage;
        stats.set_hand(Hand::MainHand, hit, 2.0, budget).unwrap();
        stats.add_hand(Hand::OffHand, budget).unwrap();
        stats.add_skill_dps();
        stats.drop_families(&[
            OutFamily::Offence,
            OutFamily::HandOffence,
            SkillDpsEntry::FAMILY,
        ]);
        assert_eq!(stats.iter().collect::<Vec<_>>(), [(OutStat::Life, 10.0)]);
        assert_eq!(stats.hands().count(), 0);
        assert_eq!(stats.skill_dps(), None);
    }
}
