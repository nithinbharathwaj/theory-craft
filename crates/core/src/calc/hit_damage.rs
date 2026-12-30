//! Hit damage of one offence pass: a type's damage range from its summed base, the average of a
//! roll, and what the enemy's resistances, armour and damage taken leave of it (design note 0010
//! §1, §4, stage `offence.hit_damage`).

// Behaviour reference: Modules/CalcOffence.lua calcPenResist, calcHitResist (lines 471-480),
// calcDamage (lines 182-231), calcResistForType (lines 829-843), calcs.offence § hit damage
// (lines 4362-4589); Modules/CalcDefence.lua calcs.armourReductionF (lines 57-65) @ 868135ae

use super::pob_math::{helpers, lua};
use super::scaler::Scaler;

/// A hit's damage range for one damage type.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DamageRange {
    /// The lowest roll.
    pub min: f64,
    /// The highest roll.
    pub max: f64,
}

/// The mods that scale a type's summed base damage into its hit damage.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DamageMods {
    /// `INC` of `Damage` and the type's damage names.
    pub increased: f64,
    /// `More` of the same names.
    pub more: f64,
    /// `More` of `Min<Type>Damage`.
    pub more_min: f64,
    /// `More` of `Max<Type>Damage`.
    pub more_max: f64,
}

impl DamageRange {
    /// No damage.
    pub const ZERO: Self = Self { min: 0.0, max: 0.0 };

    /// Whether both rolls are 0, where PoB skips a type's modifiers.
    #[must_use]
    pub fn is_zero(self) -> bool {
        self.min == 0.0 && self.max == 0.0
    }

    /// The hit damage `mods` make of this summed base: each bound scaled left to right, then
    /// rounded once (PoB's `calcDamage`).
    #[must_use]
    pub fn rolled(self, mods: &DamageMods) -> Self {
        let scaler = Scaler::new(mods.increased, mods.more);
        let bound = |base, more| helpers::round(scaler.apply_left_to_right(base) * more);
        Self {
            min: bound(self.min, mods.more_min),
            max: bound(self.max, mods.more_max),
        }
    }

    /// Both bounds multiplied by `factor`.
    #[must_use]
    pub fn scaled(self, factor: f64) -> Self {
        Self {
            min: self.min * factor,
            max: self.max * factor,
        }
    }

    /// The average roll when a hit is lucky with chance `lucky` (0 to 1): a lucky hit takes
    /// the better of two rolls.
    #[must_use]
    pub fn average(self, lucky: f64) -> f64 {
        let unlucky = self.min / 2.0 + self.max / 2.0;
        let lucky_average = self.min / 3.0 + 2.0 * self.max / 3.0;
        unlucky * (1.0 - lucky) + lucky_average * lucky
    }
}

/// The chance, 0 to 1, that a hit is lucky: certain when a flag makes it so, else the summed
/// `LuckyHitsChance` percentage, capped at 100.
#[must_use]
pub fn lucky_chance(always: bool, chance: f64) -> f64 {
    if always {
        1.0
    } else {
        lua::min(chance, 100.0) / 100.0
    }
}

/// The damage multipliers every hit of a pass takes, PoB's `allMult`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DamageEffects {
    /// `ScaledDamageEffect`.
    pub scaled: f64,
    /// `FistOfWarDamageEffect`.
    pub fist_of_war: f64,
    /// `AncestralCallDamageEffect`.
    pub ancestral_call: f64,
    /// `AncestralEmpowermentDamageEffect`.
    pub ancestral_empowerment: f64,
    /// `AncestralEmpowermentCombinedDamageEffect`.
    pub ancestral_empowerment_combined: f64,
    /// The warcry effect: `MaxOffensiveWarcryEffect` with `WarcryMaxHit`, else
    /// `OffensiveWarcryEffect`.
    pub warcry: f64,
}

impl DamageEffects {
    /// Their product, in PoB's order.
    #[must_use]
    pub fn product(&self) -> f64 {
        self.scaled
            * self.fist_of_war
            * self.ancestral_call
            * self.ancestral_empowerment
            * self.ancestral_empowerment_combined
            * self.warcry
    }
}

/// How a hit's resistance treats penetration (PoB's `calcHitResist`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ResistRule {
    /// Penetration lowers the resistance down to the minimum.
    Penetrable,
    /// A non-negative resistance is ignored (`IgnoreNonNegativeEleRes`); a negative one is
    /// penetrable.
    IgnoreNonNegative,
    /// Elemental penetration and ignoring do not apply (`CannotElePenIgnore`).
    Fixed,
}

/// The penetration a hit applies to one resistance.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Penetration {
    /// The penetration.
    pub pen: f64,
    /// The lowest the resistance can be penetrated to, when it starts above it.
    pub min: f64,
}

/// The resistance a hit meets: `resist` after `rule` and `pen`.
#[must_use]
pub fn hit_resist(resist: f64, pen: Penetration, rule: ResistRule) -> f64 {
    match rule {
        ResistRule::Fixed => resist,
        ResistRule::IgnoreNonNegative if resist >= 0.0 => 0.0,
        ResistRule::IgnoreNonNegative | ResistRule::Penetrable => {
            if resist > pen.min {
                lua::max(resist - pen.pen, pen.min)
            } else {
                resist
            }
        }
    }
}

/// The resistance a hit meets when it inverts the enemy's elemental resistance with chance
/// `invert` (0 to 1): the normal and the inverted resistance, weighted.
#[must_use]
pub fn effective_resist(resist: f64, pen: Penetration, rule: ResistRule, invert: f64) -> f64 {
    let normal = hit_resist(resist, pen, rule);
    if invert > 0.0 {
        normal * (1.0 - invert) + hit_resist(-resist, pen, rule) * invert
    } else {
        normal
    }
}

/// The enemy's increased and more damage taken from one hit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DamageTaken {
    /// The summed increased percentage.
    pub increased: f64,
    /// The more multiplier.
    pub more: f64,
}

/// The multiplier the enemy applies to a hit: damage taken, then the resistance it meets when
/// it uses one.
#[must_use]
pub fn effective_multiplier(taken: DamageTaken, resist: Option<f64>) -> f64 {
    let taken = (1.0 + taken.increased / 100.0) * taken.more;
    match resist {
        Some(resist) => taken * (1.0 - resist / 100.0),
        None => taken,
    }
}

/// The enemy's resistance of one type: `resist` capped at `max` and floored at `floor`.
#[must_use]
pub fn enemy_resist(resist: f64, max: f64, floor: f64) -> f64 {
    lua::max(lua::min(resist, max), floor)
}

/// The enemy's maximum resistance from the config's, at least `enemy_max` and at most `cap`;
/// `enemy_max` when the config gives none.
#[must_use]
pub fn enemy_max_resist(config: Option<f64>, enemy_max: f64, cap: f64) -> f64 {
    lua::min(lua::max(config.unwrap_or(enemy_max), enemy_max), cap)
}

/// The percentage of a `raw` hit that `armour` prevents, negative for armour broken below
/// zero, with the game's `ratio` (PoB's `armourReductionF`).
#[must_use]
pub fn armour_reduction(armour: f64, raw: f64, ratio: f64) -> f64 {
    if armour == 0.0 && raw == 0.0 {
        0.0
    } else if armour < 0.0 {
        let armour = -armour;
        -(armour / (armour + raw * ratio) * 100.0)
    } else {
        armour / (armour + raw * ratio) * 100.0
    }
}

/// The enemy armour a hit meets: `armour` less the `ignored` armour, not below 0, when it is
/// positive.
#[must_use]
pub fn enemy_armour(armour: f64, ignored: f64) -> f64 {
    if armour > 0.0 {
        lua::max(armour - ignored, 0.0)
    } else {
        armour
    }
}

/// How the config resolves a chance to ignore the enemy's physical damage reduction that is
/// neither 0 nor 100.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum IgnoreChanceMode {
    /// The chance as it is.
    #[default]
    Average,
    /// Always ignored (`MAX`).
    Max,
    /// Never ignored (`MIN`).
    Min,
}

impl IgnoreChanceMode {
    /// The mode of the config input `ChanceToIgnoreEnemyPhysicalDamageReductionMode`.
    #[must_use]
    pub fn from_input(input: Option<&str>) -> Self {
        match input {
            Some("MAX") => Self::Max,
            Some("MIN") => Self::Min,
            _ => Self::Average,
        }
    }

    /// The chance, in percent, a hit ignores the reduction with: `chance` capped at 100, then
    /// resolved by the mode when it is strictly between 0 and 100.
    #[must_use]
    pub fn resolve(self, chance: f64) -> f64 {
        let chance = lua::min(chance, 100.0);
        if chance <= 0.0 || chance >= 100.0 {
            return chance;
        }
        match self {
            Self::Average => chance,
            Self::Max => 100.0,
            Self::Min => 0.0,
        }
    }
}

/// What the enemy's physical damage reduction against one hit is made of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhysicalReduction {
    /// The enemy's `PhysicalDamageReduction` with the skill's `EnemyPhysicalDamageReduction`.
    pub flat: f64,
    /// The reduction from armour, a percentage.
    pub armour: f64,
    /// The chance, 0 to 1, that the hit ignores the armour.
    pub ignore_armour: f64,
    /// The share of the reduction the hit ignores, in percent
    /// (`PartialIgnoreEnemyPhysicalDamageReduction`).
    pub partial_ignore: f64,
    /// The resolved chance to ignore the reduction, in percent.
    pub ignore_chance: f64,
}

/// The game's bounds on physical damage reduction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReductionCaps {
    /// How far below 0 broken armour can take it (`NegArmourDmgBonusCap`).
    pub negative: f64,
    /// The highest it can be (`EnemyPhysicalDamageReductionCap`).
    pub max: f64,
}

impl PhysicalReduction {
    /// The physical resistance the hit meets: the reduction within `caps`, a positive one
    /// lessened by what the hit ignores.
    #[must_use]
    pub fn resist(&self, caps: ReductionCaps) -> f64 {
        let reduction = self.flat + self.armour * (1.0 - self.ignore_armour);
        let resist = lua::min(lua::max(-caps.negative, reduction), caps.max);
        if resist > 0.0 {
            resist * (1.0 - (self.partial_ignore / 100.0 + self.ignore_chance / 100.0))
        } else {
            resist
        }
    }
}

/// One inner pass's damage of every type added up, in PoB's order.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HitTotals {
    /// The summed lowest rolls.
    pub min: f64,
    /// The summed highest rolls.
    pub max: f64,
    /// The summed averages.
    pub average: f64,
}

impl HitTotals {
    /// Adds one type's `range` and `average`.
    pub fn add(&mut self, range: DamageRange, average: f64) {
        self.average += average;
        self.min += range.min;
        self.max += range.max;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn range(min: f64, max: f64) -> DamageRange {
        DamageRange { min, max }
    }

    fn bits(value: f64) -> u64 {
        value.to_bits()
    }

    const NO_MODS: DamageMods = DamageMods {
        increased: 0.0,
        more: 1.0,
        more_min: 1.0,
        more_max: 1.0,
    };

    #[test]
    fn rolled_scales_left_to_right_then_rounds_each_bound_once() {
        // 3 × 1.4 × 2.5 is 10.499999999999998 left to right and rounds to 10, where the
        // finished factor would give 10.5 and 11.
        let mods = DamageMods {
            increased: 40.0,
            more: 2.5,
            more_min: 1.0,
            more_max: 2.0,
        };
        assert_eq!(range(3.0, 3.0).rolled(&mods), range(10.0, 21.0));
        assert_eq!(range(0.5, 1.49).rolled(&NO_MODS), range(1.0, 1.0));
        assert_eq!(range(-2.5, 0.0).rolled(&NO_MODS), range(-2.0, 0.0));
    }

    #[test]
    fn is_zero_holds_only_when_both_bounds_are_zero() {
        assert!(DamageRange::ZERO.is_zero());
        assert!(range(-0.0, 0.0).is_zero());
        assert!(!range(0.0, 1.0).is_zero());
        assert!(!range(1.0, 0.0).is_zero());
    }

    #[test]
    fn average_weights_the_unlucky_and_lucky_averages_by_the_lucky_chance() {
        let hit = range(10.0, 31.0);
        assert_eq!(bits(hit.average(0.0)), bits(20.5));
        assert_eq!(bits(hit.average(1.0)), bits(10.0 / 3.0 + 62.0 / 3.0));
        let half = 20.5 * 0.5 + (10.0 / 3.0 + 62.0 / 3.0) * 0.5;
        assert_eq!(bits(hit.average(0.5)), bits(half));
        assert_eq!(hit.scaled(2.0), range(20.0, 62.0));
    }

    #[test]
    fn lucky_chance_is_certain_with_a_flag_else_the_capped_sum() {
        assert_eq!(bits(lucky_chance(true, 0.0)), bits(1.0));
        assert_eq!(bits(lucky_chance(false, 25.0)), bits(0.25));
        assert_eq!(bits(lucky_chance(false, 150.0)), bits(1.0));
    }

    #[test]
    fn damage_effects_multiply_in_pob_order() {
        let effects = DamageEffects {
            scaled: 1.1,
            fist_of_war: 1.3,
            ancestral_call: 1.7,
            ancestral_empowerment: 1.0,
            ancestral_empowerment_combined: 1.0,
            warcry: 0.9,
        };
        assert_eq!(
            bits(effects.product()),
            bits(1.1 * 1.3 * 1.7 * 1.0 * 1.0 * 0.9)
        );
    }

    #[test]
    fn hit_resist_penetrates_down_to_the_minimum_only_from_above_it() {
        let pen = Penetration {
            pen: 30.0,
            min: 5.0,
        };
        assert_eq!(hit_resist(75.0, pen, ResistRule::Penetrable), 45.0);
        assert_eq!(hit_resist(20.0, pen, ResistRule::Penetrable), 5.0);
        assert_eq!(hit_resist(5.0, pen, ResistRule::Penetrable), 5.0);
        assert_eq!(hit_resist(-10.0, pen, ResistRule::Penetrable), -10.0);
    }

    #[test]
    fn hit_resist_ignores_a_non_negative_resist_and_a_fixed_rule_ignores_penetration() {
        let pen = Penetration {
            pen: 30.0,
            min: 0.0,
        };
        assert_eq!(hit_resist(0.0, pen, ResistRule::IgnoreNonNegative), 0.0);
        assert_eq!(hit_resist(40.0, pen, ResistRule::IgnoreNonNegative), 0.0);
        assert_eq!(hit_resist(-20.0, pen, ResistRule::IgnoreNonNegative), -20.0);
        assert_eq!(hit_resist(40.0, pen, ResistRule::Fixed), 40.0);
    }

    #[test]
    fn effective_resist_weights_the_inverted_resist_by_its_chance() {
        let pen = Penetration {
            pen: 10.0,
            min: 0.0,
        };
        let rule = ResistRule::Penetrable;
        assert_eq!(effective_resist(50.0, pen, rule, 0.0), 40.0);
        assert_eq!(effective_resist(50.0, pen, rule, 1.0), -50.0);
        assert_eq!(bits(effective_resist(50.0, pen, rule, 0.5)), bits(-5.0));
    }

    #[test]
    fn effective_multiplier_applies_damage_taken_then_the_resist_used() {
        let taken = DamageTaken {
            increased: 20.0,
            more: 1.5,
        };
        assert_eq!(bits(effective_multiplier(taken, None)), bits(1.2 * 1.5));
        let resisted = 1.2 * 1.5 * (1.0 - 40.0 / 100.0);
        assert_eq!(
            bits(effective_multiplier(taken, Some(40.0))),
            bits(resisted)
        );
    }

    #[test]
    fn enemy_resists_are_bounded_by_the_max_and_the_floor() {
        assert_eq!(enemy_resist(80.0, 75.0, -200.0), 75.0);
        assert_eq!(enemy_resist(-250.0, 75.0, -200.0), -200.0);
        assert_eq!(enemy_max_resist(None, 75.0, 90.0), 75.0);
        assert_eq!(enemy_max_resist(Some(50.0), 75.0, 90.0), 75.0);
        assert_eq!(enemy_max_resist(Some(85.0), 75.0, 90.0), 85.0);
        assert_eq!(enemy_max_resist(Some(95.0), 75.0, 90.0), 90.0);
    }

    #[test]
    fn armour_reduction_handles_zero_and_broken_armour() {
        assert_eq!(armour_reduction(0.0, 0.0, 10.0), 0.0);
        assert_eq!(armour_reduction(0.0, 50.0, 10.0), 0.0);
        assert_eq!(armour_reduction(1000.0, 0.0, 10.0), 100.0);
        assert_eq!(bits(armour_reduction(1000.0, 100.0, 10.0)), bits(50.0));
        assert_eq!(bits(armour_reduction(-1000.0, 100.0, 10.0)), bits(-50.0));
    }

    #[test]
    fn enemy_armour_subtracts_ignored_armour_from_positive_armour_only() {
        assert_eq!(enemy_armour(500.0, 200.0), 300.0);
        assert_eq!(enemy_armour(500.0, 800.0), 0.0);
        assert_eq!(enemy_armour(-300.0, 800.0), -300.0);
    }

    #[test]
    fn ignore_chance_mode_resolves_only_a_partial_chance() {
        assert_eq!(
            IgnoreChanceMode::from_input(Some("MAX")),
            IgnoreChanceMode::Max
        );
        assert_eq!(
            IgnoreChanceMode::from_input(Some("MIN")),
            IgnoreChanceMode::Min
        );
        assert_eq!(
            IgnoreChanceMode::from_input(Some("AVERAGE")),
            IgnoreChanceMode::Average
        );
        assert_eq!(
            IgnoreChanceMode::from_input(None),
            IgnoreChanceMode::Average
        );
        for (mode, partial) in [
            (IgnoreChanceMode::Average, 40.0),
            (IgnoreChanceMode::Max, 100.0),
            (IgnoreChanceMode::Min, 0.0),
        ] {
            assert_eq!(mode.resolve(40.0), partial, "{mode:?}");
            assert_eq!(mode.resolve(0.0), 0.0, "{mode:?}");
            assert_eq!(mode.resolve(150.0), 100.0, "{mode:?}");
            assert_eq!(mode.resolve(-5.0), -5.0, "{mode:?}");
        }
    }

    #[test]
    fn physical_resist_is_capped_then_lessened_by_what_the_hit_ignores() {
        let caps = ReductionCaps {
            negative: 100.0,
            max: 75.0,
        };
        let reduction = PhysicalReduction {
            flat: 10.0,
            armour: 40.0,
            ignore_armour: 0.5,
            partial_ignore: 20.0,
            ignore_chance: 30.0,
        };
        assert_eq!(
            bits(reduction.resist(caps)),
            bits(30.0 * (1.0 - (0.2 + 0.3)))
        );
        let capped = PhysicalReduction {
            armour: 90.0,
            ignore_armour: 0.0,
            partial_ignore: 0.0,
            ignore_chance: 0.0,
            ..reduction
        };
        assert_eq!(capped.resist(caps), 75.0);
        let broken = PhysicalReduction {
            flat: 0.0,
            armour: -150.0,
            ..capped
        };
        assert_eq!(broken.resist(caps), -100.0);
        let negative = PhysicalReduction {
            armour: -20.0,
            partial_ignore: 50.0,
            ..broken
        };
        assert_eq!(negative.resist(caps), -20.0);
    }

    #[test]
    fn hit_totals_add_each_types_range_and_average() {
        let mut totals = HitTotals::default();
        totals.add(range(1.0, 3.0), 2.0);
        totals.add(range(4.0, 6.0), 5.5);
        assert_eq!(
            totals,
            HitTotals {
                min: 5.0,
                max: 9.0,
                average: 7.5
            }
        );
    }
}
