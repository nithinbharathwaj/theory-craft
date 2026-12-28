//! The scaling rule "base × (1 + increased / 100) × more", in PoB's operation order
//! (ADR-0001 §4).
//!
//! Floating-point multiplication is not associative, so the order is part of the result. PoB
//! builds the factor first, `(1 + increased / 100) × more`, and multiplies the base by it last:
//! `3 × ((1 + 15/100) × 0.7)` and `(3 × (1 + 15/100)) × 0.7` differ in the last bit. It also
//! adds 1 to `increased / 100` rather than dividing `100 + increased`, which differs for
//! `increased = 14`. Every PoB value scaled by `calcLib.mod` or `calcLib.val` depends on this
//! order: life, mana, spirit, attributes, resistances and base defences among them.

// Behaviour reference: Modules/CalcTools.lua calcLib.mod, calcLib.mods, calcLib.val;
// Modules/CalcPerform.lua calcBuffRadius @ 0ed218c5

/// The modifiers that scale one value: the sum of its increased and reduced percentages, and
/// the product of its more and less multipliers.
///
/// Each input must already be folded in PoB's order (for a ModDB, its `Sum` and `More`
/// queries); the scaler only fixes how the two combine with a base.
///
/// ```
/// use tc_core::calc::scaler::Scaler;
///
/// let scaler = Scaler::new(50.0, 1.2);
/// assert_eq!(scaler.factor(), 1.7999999999999998);
/// assert_eq!(scaler.apply(10.0), 18.0);
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scaler {
    increased: f64,
    more: f64,
}

impl Scaler {
    /// A scaler from the summed increased percentage and the more multiplier product.
    #[must_use]
    pub const fn new(increased: f64, more: f64) -> Self {
        Self { increased, more }
    }

    /// The summed increased percentage.
    #[must_use]
    pub const fn increased(self) -> f64 {
        self.increased
    }

    /// The more multiplier product.
    #[must_use]
    pub const fn more(self) -> f64 {
        self.more
    }

    /// The combined factor `(1 + increased / 100) × more` (PoB's `calcLib.mod`).
    #[must_use]
    pub fn factor(self) -> f64 {
        (1.0 + self.increased / 100.0) * self.more
    }

    /// `base × factor`, multiplying by the finished [`factor`](Self::factor) last.
    #[must_use]
    pub fn apply(self, base: f64) -> f64 {
        base * self.factor()
    }

    /// `base × (1 + increased / 100) × more`, multiplied left to right: the base by the
    /// increased factor first, then by `more`. PoB writes some scalings inline in this order
    /// rather than through `calcLib`, such as the Presence and Surrounded radii and areas
    /// (`CalcPerform.lua` `calcBuffRadius`); their results differ from [`apply`](Self::apply)'s
    /// in the last bit.
    ///
    /// ```
    /// use tc_core::calc::scaler::Scaler;
    ///
    /// let scaler = Scaler::new(15.0, 0.7);
    /// assert_eq!(scaler.apply_left_to_right(3.0), 2.4149999999999996);
    /// assert_eq!(scaler.apply(3.0), 2.415);
    /// ```
    #[must_use]
    pub fn apply_left_to_right(self, base: f64) -> f64 {
        base * (1.0 + self.increased / 100.0) * self.more
    }

    /// PoB's `calcLib.val`: a base equal to 0 (either sign) gives `+0` without building the
    /// scaler; any other base, NaN included, is [`apply`](Self::apply)'d.
    ///
    /// `scaler` runs only when the base is not 0, so the modifiers are never read for a zero
    /// base, as in PoB.
    ///
    /// # Errors
    ///
    /// Whatever `scaler` returns.
    ///
    /// ```
    /// use tc_core::calc::scaler::Scaler;
    ///
    /// let zero = Scaler::apply_nonzero(-0.0, || Err("not read"));
    /// assert_eq!(zero.map(f64::to_bits), Ok(0.0_f64.to_bits()));
    /// assert_eq!(Scaler::apply_nonzero(2.0, || Ok::<_, ()>(Scaler::new(50.0, 1.0))), Ok(3.0));
    /// ```
    pub fn apply_nonzero<E>(base: f64, scaler: impl FnOnce() -> Result<Self, E>) -> Result<f64, E> {
        if base == 0.0 {
            return Ok(0.0);
        }
        scaler().map(|scaler| scaler.apply(base))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factor_adds_one_to_increased_over_hundred_then_multiplies_more() {
        assert_eq!(
            Scaler::new(14.0, 1.0).factor().to_bits(),
            0x3ff2_3d70_a3d7_0a3e,
            "1 + 14/100, not 114/100"
        );
    }

    #[test]
    fn apply_multiplies_base_by_finished_factor_last() {
        assert_eq!(
            Scaler::new(15.0, 0.7).apply(3.0).to_bits(),
            0x4003_51eb_851e_b852,
            "3 × (1.15 × 0.7), not (3 × 1.15) × 0.7"
        );
    }

    #[test]
    fn apply_left_to_right_multiplies_base_by_increased_before_more() {
        assert_eq!(
            Scaler::new(15.0, 0.7).apply_left_to_right(3.0).to_bits(),
            0x4003_51eb_851e_b851,
            "(3 × 1.15) × 0.7, not 3 × (1.15 × 0.7)"
        );
    }

    #[test]
    fn apply_nonzero_zero_base_gives_positive_zero_without_reading_modifiers() {
        for base in [0.0, -0.0] {
            let got = Scaler::apply_nonzero(base, || -> Result<Scaler, ()> {
                panic!("modifiers read for a zero base")
            });
            assert_eq!(got.map(f64::to_bits), Ok(0.0_f64.to_bits()));
        }
    }

    #[test]
    fn apply_nonzero_nan_base_is_scaled_to_nan() {
        let got = Scaler::apply_nonzero(f64::NAN, || Ok::<_, ()>(Scaler::new(0.0, 1.0)));
        assert!(got.is_ok_and(f64::is_nan));
    }

    #[test]
    fn apply_nonzero_scaler_error_is_returned() {
        assert_eq!(Scaler::apply_nonzero(1.0, || Err("budget")), Err("budget"));
    }
}
