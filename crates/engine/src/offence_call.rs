//! What one `calcs.offence` call builds for its loops: the pass list with each hand's source,
//! the conversion table and loop A's cross-hand carry
//! (docs/design/notes/0010-offence-framework.md §7.3).

// Behaviour reference: Modules/CalcOffence.lua calcs.offence § conversion table
// (lines 2583-2664), configure damage passes (lines 2666-2750), loop A's stored accuracy
// (lines 2841-2843, 2904-2909) @ 868135ae

use tc_core::calc::conversion::ConversionMatrix;

use crate::SkillRef;
use crate::offence::PassList;
use crate::weapon::WeaponSource;

/// The main hand's accuracy, stored for an off hand whose accuracy is the main hand's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StoredAccuracy {
    /// `storedMainHandAccuracy`.
    pub accuracy: f64,
    /// `storedMainHandAccuracyVsEnemy`.
    pub vs_enemy: f64,
}

/// One offence call's pass list, hand sources, conversion table and loop A's carry.
#[derive(Clone, Debug, PartialEq)]
pub struct OffenceCall {
    skill: Option<SkillRef>,
    passes: PassList,
    sources: [Option<WeaponSource>; 2],
    conversion: Option<ConversionMatrix>,
    main_hand_accuracy: Option<StoredAccuracy>,
}

impl OffenceCall {
    /// A call with no pass list built yet: a non-attack's, no source, no table, no carry.
    pub(crate) const fn new() -> Self {
        Self {
            skill: None,
            passes: PassList::NonAttack,
            sources: [None, None],
            conversion: None,
            main_hand_accuracy: None,
        }
    }

    /// The skill whose pass list this is, once built.
    #[must_use]
    pub fn skill(&self) -> Option<&SkillRef> {
        self.skill.as_ref()
    }

    /// The pass list.
    #[must_use]
    pub fn passes(&self) -> PassList {
        self.passes
    }

    /// The source of each hand that has a pass, main hand first.
    #[must_use]
    pub fn sources(&self) -> &[Option<WeaponSource>; 2] {
        &self.sources
    }

    /// The conversion table, once built.
    #[must_use]
    pub fn conversion(&self) -> Option<&ConversionMatrix> {
        self.conversion.as_ref()
    }

    /// The main hand's stored accuracy, once loop A stored it.
    #[must_use]
    pub fn main_hand_accuracy(&self) -> Option<StoredAccuracy> {
        self.main_hand_accuracy
    }

    /// Replaces the conversion table.
    pub(crate) fn set_conversion(&mut self, conversion: ConversionMatrix) {
        self.conversion = Some(conversion);
    }

    /// Replaces the skill, the pass list and the hand sources, and clears loop A's carry.
    pub(crate) fn set_passes(
        &mut self,
        skill: &SkillRef,
        passes: PassList,
        sources: [Option<WeaponSource>; 2],
    ) {
        self.skill = Some(skill.clone());
        self.passes = passes;
        self.sources = sources;
        self.main_hand_accuracy = None;
    }

    /// Stores the main hand's accuracy.
    pub(crate) fn set_main_hand_accuracy(&mut self, accuracy: StoredAccuracy) {
        self.main_hand_accuracy = Some(accuracy);
    }
}

#[cfg(test)]
mod tests {
    use tc_core::calc::conversion::ConversionSums;

    use super::*;
    use crate::offence::AttackHands;

    #[test]
    fn set_passes_replaces_passes_and_sources_and_clears_the_carry() {
        let mut call = OffenceCall::new();
        assert_eq!(call.passes(), PassList::NonAttack);
        let stored = StoredAccuracy {
            accuracy: 100.0,
            vs_enemy: 90.0,
        };
        call.set_main_hand_accuracy(stored);
        call.set_conversion(ConversionMatrix::new(&ConversionSums::default()));
        assert_eq!(call.main_hand_accuracy(), Some(stored));
        let passes = PassList::Attack(AttackHands::MainHand);
        let skill = SkillRef {
            index: 0,
            id: crate::SkillId::new("Strike").unwrap(),
        };
        assert_eq!(call.skill(), None);
        call.set_passes(&skill, passes, [Some(WeaponSource::default()), None]);
        assert_eq!(call.skill(), Some(&skill));
        assert_eq!(call.passes(), passes);
        assert_eq!(call.sources(), &[Some(WeaponSource::default()), None]);
        assert_eq!(call.main_hand_accuracy(), None);
        assert!(call.conversion().is_some());
    }
}
