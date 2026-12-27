//! How an attack's combined output comes from its main-hand and off-hand values (design note
//! 0010 §2).

// Behaviour reference: Modules/CalcOffence.lua calcs.offence § combineStat (lines 2752-2839)
// @ 868135ae

use super::pob_math::lua;

/// The values of one stat in the main-hand and off-hand tables, `None` where the table does
/// not hold it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PerHand {
    /// The main hand's value.
    pub main_hand: Option<f64>,
    /// The off hand's value.
    pub off_hand: Option<f64>,
}

/// Which hands an attack uses, and whether its dual-wield hits combine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Wielding {
    /// One hand attacks, or none: PoB's `bothWeaponAttack` is false.
    Single,
    /// Both hands attack, alternating or each with its own hit.
    Dual,
    /// Both hands attack and their hits combine into one (`combinesHitsWhenDualWielding`).
    DualCombined,
}

/// A mode of PoB's `combineStat`.
///
/// ```
/// use tc_core::calc::hands::{Combine, PerHand, Wielding};
///
/// let speed = PerHand { main_hand: Some(1.0), off_hand: Some(3.0) };
/// assert_eq!(Combine::HarmonicMean.apply(speed, Wielding::Dual), Some(1.5));
/// assert_eq!(Combine::HarmonicMean.apply(speed, Wielding::Single), Some(1.0));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Combine {
    /// The main hand's value, else the off hand's.
    Or,
    /// The sum.
    Add,
    /// The mean.
    Average,
    /// For combined hits, the chance either hand crits, `main + off − main × off / 100`;
    /// otherwise the mean.
    Crit,
    /// The harmonic mean, or 0 when either hand is 0.
    HarmonicMean,
    /// The sum for combined hits, otherwise half of it.
    Dps,
}

impl Combine {
    /// The combined value of `hands`: the [`Or`](Self::Or) value whenever one hand attacks,
    /// as PoB does for every mode. A missing hand counts as 0, except for
    /// [`HarmonicMean`](Self::HarmonicMean), which needs both and is `None` without them.
    #[must_use]
    pub fn apply(self, hands: PerHand, wielding: Wielding) -> Option<f64> {
        if self == Self::Or || wielding == Wielding::Single {
            return hands.main_hand.or(hands.off_hand);
        }
        let main = hands.main_hand.unwrap_or(0.0);
        let off = hands.off_hand.unwrap_or(0.0);
        let combined = wielding == Wielding::DualCombined;
        match self {
            Self::Or => hands.main_hand.or(hands.off_hand),
            Self::Add => Some(main + off),
            Self::Average => Some((main + off) / 2.0),
            Self::Crit if combined => Some(main + off - main * off / 100.0),
            Self::Crit => Some((main + off) / 2.0),
            Self::HarmonicMean => {
                let (main, off) = (hands.main_hand?, hands.off_hand?);
                if main == 0.0 || off == 0.0 {
                    Some(0.0)
                } else {
                    Some(2.0 / ((1.0 / main) + (1.0 / off)))
                }
            }
            Self::Dps if combined => Some(main + off),
            Self::Dps => Some((main + off) / 2.0),
        }
    }
}

/// Both hands' values of a stat that applies per inflicted instance, each weighted by its share of
/// `weights`, the hands' inflict chances times their hit chances (PoB's `CHANCE` mode once both
/// hands hold the stat).
#[must_use]
pub fn chance_weighted(main: f64, off: f64, weights: [f64; 2]) -> f64 {
    let [main_weight, off_weight] = weights;
    let main_portion = main_weight / (main_weight + off_weight);
    let off_portion = off_weight / (main_weight + off_weight);
    main * main_portion + off * off_portion
}

/// Both hands' DPS of an ailment (PoB's `CHANCE_AILMENT` mode once both hands hold it): the
/// stronger hand's on `max_share` of the stacks, the weaker hand's on the rest.
#[must_use]
pub fn ailment_weighted(main: f64, off: f64, max_share: f64) -> f64 {
    let strongest = lua::max(main, off);
    let weakest = lua::min(main, off);
    strongest * max_share + weakest * (1.0 - max_share)
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn hands(main: f64, off: f64) -> PerHand {
        PerHand {
            main_hand: Some(main),
            off_hand: Some(off),
        }
    }

    fn bits(value: Option<f64>) -> Option<u64> {
        value.map(f64::to_bits)
    }

    #[test]
    fn one_hand_takes_the_main_hand_else_the_off_hand_in_every_mode() {
        let off_only = PerHand {
            main_hand: None,
            off_hand: Some(4.0),
        };
        for mode in [
            Combine::Or,
            Combine::Add,
            Combine::Average,
            Combine::Crit,
            Combine::HarmonicMean,
            Combine::Dps,
        ] {
            assert_eq!(mode.apply(hands(2.0, 4.0), Wielding::Single), Some(2.0));
            assert_eq!(mode.apply(off_only, Wielding::Single), Some(4.0));
            assert_eq!(mode.apply(PerHand::default(), Wielding::Single), None);
        }
        assert_eq!(
            Combine::Or.apply(hands(2.0, 4.0), Wielding::Dual),
            Some(2.0)
        );
    }

    #[test]
    fn dual_wield_averages_adds_and_halves_dps_with_missing_hands_as_zero() {
        let main_only = PerHand {
            main_hand: Some(6.0),
            off_hand: None,
        };
        assert_eq!(Combine::Add.apply(main_only, Wielding::Dual), Some(6.0));
        assert_eq!(Combine::Average.apply(main_only, Wielding::Dual), Some(3.0));
        assert_eq!(Combine::Dps.apply(main_only, Wielding::Dual), Some(3.0));
        assert_eq!(
            Combine::Dps.apply(main_only, Wielding::DualCombined),
            Some(6.0)
        );
    }

    #[test]
    fn crit_averages_unless_hits_combine() {
        let crit = hands(10.0, 0.0);
        assert_eq!(Combine::Crit.apply(crit, Wielding::Dual), Some(5.0));
        assert_eq!(
            Combine::Crit.apply(hands(50.0, 50.0), Wielding::DualCombined),
            Some(75.0)
        );
    }

    #[test]
    fn harmonic_mean_is_zero_when_a_hand_is_zero_and_needs_both_hands() {
        assert_eq!(
            Combine::HarmonicMean.apply(hands(0.0, 3.0), Wielding::Dual),
            Some(0.0)
        );
        let main_only = PerHand {
            main_hand: Some(2.0),
            off_hand: None,
        };
        assert_eq!(Combine::HarmonicMean.apply(main_only, Wielding::Dual), None);
    }

    #[test]
    fn port_dual_wield_double_golden_combines_bit_for_bit() {
        // port-attacks-dual-wield-double-warrior-l50: Boneshatter with two Marauding Maces.
        let average = Combine::Dps.apply(hands(429.0, 65.5), Wielding::Dual);
        assert_eq!(bits(average), bits(Some(247.25)));
        let crit = Combine::Crit.apply(hands(10.0, 0.0), Wielding::Dual);
        assert_eq!(bits(crit), bits(Some(5.0)));
        let speed = Combine::HarmonicMean.apply(hands(1.05, 2.1), Wielding::Dual);
        assert_eq!(bits(speed), bits(Some(1.400_000_000_000_000_1)));
        let dps = Combine::Dps.apply(hands(1201.2, 183.4), Wielding::Dual);
        assert_eq!(bits(dps), bits(Some(692.300_000_000_000_1)));
    }

    #[test]
    fn chance_weighted_takes_each_hand_by_its_share_of_the_weights() {
        let combined = chance_weighted(100.0, 40.0, [30.0, 10.0]);
        assert_eq!(bits(Some(combined)), bits(Some(100.0 * 0.75 + 40.0 * 0.25)));
    }

    #[test]
    fn ailment_weighted_puts_the_stronger_hand_on_its_share_of_stacks() {
        assert_eq!(ailment_weighted(10.0, 30.0, 1.0), 30.0);
        assert_eq!(ailment_weighted(30.0, 10.0, 0.5), 20.0);
    }
}
