//! PoB's rounding helpers from `Modules/Common.lua`, with the results PoB gives bit for bit.
//!
//! Each PoB helper takes an optional second argument; here the one-argument form and the form
//! with places (or a step) are separate functions. A `nil` second argument is the one-argument
//! form. With `places`, a helper scales `x` by `10^places` (Lua's `10 ^ places`, so
//! [`lua::pow`]), rounds the product, and divides by the same power: the product's own
//! rounding decides ties, so `round_to(1.005, 2.0)` is `1`, not `1.01`.
//!
//! The L0 helpers corpus (crosscheck §8.1, eval kind `l0-helpers`) checks every function here
//! against PoB.

use super::lua;

/// The amount PoB's `floor(val, dec)` adds before flooring, so that a product a hair below an
/// integer still floors to it.
const FLOOR_SLACK: f64 = 0.0001;

/// `10^places`, computed as Lua's `10 ^ places`.
fn scale(places: f64) -> f64 {
    lua::pow(10.0, places)
}

// Behaviour reference: Modules/Common.lua round @ 0ed218c5

/// PoB's `round(x)`: `floor(x + 0.5)`, so ties go up and `round(-2.5)` is `-2`.
///
/// ```
/// use tc_core::calc::pob_math::helpers::round;
///
/// assert_eq!(round(-2.5), -2.0);
/// assert_eq!(round(0.49999999999999994), 1.0);
/// ```
#[must_use]
pub fn round(x: f64) -> f64 {
    lua::floor(x + 0.5)
}

/// PoB's `round(x, places)`: [`round`] of `x · 10^places`, divided by `10^places`.
///
/// ```
/// use tc_core::calc::pob_math::helpers::round_to;
///
/// assert_eq!(round_to(1.005, 2.0), 1.0);
/// assert_eq!(round_to(2.675, 2.0), 2.68);
/// assert_eq!(round_to(2.5, -1.0), 0.0);
/// ```
#[must_use]
pub fn round_to(x: f64, places: f64) -> f64 {
    let scale = scale(places);
    round(x * scale) / scale
}

// Behaviour reference: Modules/Common.lua floor @ 0ed218c5

/// PoB's global `floor(x)`: [`lua::floor`].
#[must_use]
pub fn floor(x: f64) -> f64 {
    lua::floor(x)
}

/// PoB's global `floor(x, places)`: the floor of `x · 10^places + 0.0001`, divided by
/// `10^places`, so `floor_to(0.29, 2.0)` is `0.29` although `0.29 · 100` is `28.999999999999996`.
#[must_use]
pub fn floor_to(x: f64, places: f64) -> f64 {
    let scale = scale(places);
    lua::floor(x * scale + FLOOR_SLACK) / scale
}

// Behaviour reference: Modules/Common.lua roundSymmetric @ 0ed218c5

/// Rounds `y` half away from zero, on the side that `non_negative` names.
fn half_away(y: f64, non_negative: bool) -> f64 {
    if non_negative {
        lua::floor(y + 0.5)
    } else {
        lua::ceil(y - 0.5)
    }
}

/// PoB's `roundSymmetric(x)`: rounds half away from zero, so `-2.5` gives `-3`.
///
/// A NaN `x` gives NaN.
#[must_use]
pub fn round_symmetric(x: f64) -> f64 {
    half_away(x, x >= 0.0)
}

/// PoB's `roundSymmetric(x, places)`: [`round_symmetric`] at `places` decimal places.
///
/// The side is chosen by the sign of `x`, not of the scaled product, so a tiny negative `x`
/// whose product underflows to `-0` still rounds to `-0`.
#[must_use]
pub fn round_symmetric_to(x: f64, places: f64) -> f64 {
    let scale = scale(places);
    half_away(x * scale, x >= 0.0) / scale
}

// Behaviour reference: Modules/Common.lua floorSymmetric @ 0ed218c5

/// PoB's `floorSymmetric(x)`: rounds toward zero. Like [`lua::modf`], whose results PoB returns
/// unchanged, it gives the integral part and the fraction; callers that assign it keep only the
/// first.
///
/// ```
/// use tc_core::calc::pob_math::helpers::floor_symmetric;
///
/// assert_eq!(floor_symmetric(-2.5), (-2.0, -0.5));
/// ```
#[must_use]
pub fn floor_symmetric(x: f64) -> (f64, f64) {
    lua::modf(x)
}

/// PoB's `floorSymmetric(x, places)`: the integral part of `x · 10^places`, divided by
/// `10^places`. Unlike [`floor_symmetric`] it gives one result.
#[must_use]
pub fn floor_symmetric_to(x: f64, places: f64) -> f64 {
    let scale = scale(places);
    lua::modf(x * scale).0 / scale
}

// Behaviour reference: Modules/Common.lua ceilSymmetric @ 0ed218c5

/// Rounds `y` away from zero, on the side that `non_negative` names.
fn away(y: f64, non_negative: bool) -> f64 {
    if non_negative {
        lua::ceil(y)
    } else {
        lua::floor(y)
    }
}

/// PoB's `ceilSymmetric(x)`: rounds away from zero, so `-2.1` gives `-3`.
#[must_use]
pub fn ceil_symmetric(x: f64) -> f64 {
    away(x, x >= 0.0)
}

/// PoB's `ceilSymmetric(x, places)`: [`ceil_symmetric`] at `places` decimal places, the side
/// chosen by the sign of `x` as in [`round_symmetric_to`].
#[must_use]
pub fn ceil_symmetric_to(x: f64, places: f64) -> f64 {
    let scale = scale(places);
    away(x * scale, x >= 0.0) / scale
}

// Behaviour reference: Modules/Common.lua alwaysPositiveRound @ 0ed218c5

/// PoB's `alwaysPositiveRound(x)`: [`floor_symmetric`] of `x + 0.5`, both results kept, so
/// ties go up for positive `x` and `-2.5` gives `-2`.
#[must_use]
pub fn always_positive_round(x: f64) -> (f64, f64) {
    floor_symmetric(x + 0.5)
}

/// PoB's `alwaysPositiveRound(x, places)`: the integral part of `x · 10^places + 0.5`, divided
/// by `10^places`. It gives one result.
#[must_use]
pub fn always_positive_round_to(x: f64, places: f64) -> f64 {
    let scale = scale(places);
    always_positive_round(x * scale).0 / scale
}

// Behaviour reference: Modules/Common.lua ceil_b, floor_b @ 0ed218c5

/// PoB's `ceil_b(x, base)`: `base · ceil(x / base)`, the smallest multiple of `base` not below
/// `x`. PoB's `ceil_b(x)` is `ceil_to_multiple(x, 1.0)`.
///
/// The product is not corrected, so `ceil_to_multiple(0.3, 0.1)` is `0.30000000000000004`; a
/// zero `base` gives NaN.
#[must_use]
pub fn ceil_to_multiple(x: f64, base: f64) -> f64 {
    base * lua::ceil(x / base)
}

/// PoB's `floor_b(x, base)`: `base · floor(x / base)`, the largest multiple of `base` not above
/// `x`. PoB's `floor_b(x)` is `floor_to_multiple(x, 1.0)`.
///
/// The quotient is not corrected, so `floor_to_multiple(0.3, 0.1)` is `0.2`; a zero `base` gives
/// NaN.
#[must_use]
pub fn floor_to_multiple(x: f64, base: f64) -> f64 {
    base * lua::floor(x / base)
}

// Behaviour reference: Modules/Common.lua triangular @ 0ed218c5

/// PoB's `triangular(n)`: `n · (n + 1) / 2`, the `n`-th triangular number for a whole `n`.
#[must_use]
pub fn triangular(n: f64) -> f64 {
    n * (n + 1.0) / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bits(x: f64) -> u64 {
        x.to_bits()
    }

    #[test]
    fn round_ties_go_up_and_negative_half_is_positive_zero() {
        assert_eq!(round(2.5), 3.0);
        assert_eq!(round(-2.5), -2.0);
        assert_eq!(bits(round(-0.5)), bits(0.0));
        assert_eq!(round(0.499_999_999_999_999_94), 1.0);
    }

    #[test]
    fn round_to_rounds_the_scaled_product() {
        assert_eq!(round_to(1.005, 2.0), 1.0);
        assert_eq!(round_to(2.675, 2.0), 2.68);
        assert_eq!(round_to(-0.125, 2.0), -0.12);
        assert_eq!(round_to(f64::MAX, 2.0), f64::INFINITY);
        assert_eq!(round_to(2.5, -1.0), 0.0);
        assert_eq!(round_to(15.0, -1.0), 20.0);
    }

    #[test]
    fn floor_to_adds_slack_before_flooring() {
        assert_eq!(floor(-0.5), -1.0);
        assert_eq!(floor_to(0.29, 2.0), 0.29);
        assert_eq!(floor_to(0.289, 2.0), 0.28);
        assert_eq!(floor_to(-0.001, 2.0), -0.01);
    }

    #[test]
    fn round_symmetric_rounds_half_away_from_zero() {
        assert_eq!(round_symmetric(2.5), 3.0);
        assert_eq!(round_symmetric(-2.5), -3.0);
        assert_eq!(bits(round_symmetric(-0.4)), bits(-0.0));
        assert_eq!(round_symmetric_to(-1.25, 1.0), -1.3);
        assert!(round_symmetric(f64::NAN).is_nan());
    }

    #[test]
    fn symmetric_side_follows_x_when_the_product_underflows() {
        let tiny = -f64::from_bits(1);
        assert_eq!(bits(round_symmetric_to(tiny, -23.0)), bits(-0.0));
    }

    #[test]
    fn floor_symmetric_keeps_both_results_only_without_places() {
        assert_eq!(floor_symmetric(2.5), (2.0, 0.5));
        let (integral, fraction) = floor_symmetric(-0.5);
        assert_eq!((bits(integral), fraction), (bits(-0.0), -0.5));
        assert_eq!(floor_symmetric_to(-1.239, 2.0), -1.23);
    }

    #[test]
    fn ceil_symmetric_rounds_away_from_zero() {
        assert_eq!(ceil_symmetric(2.1), 3.0);
        assert_eq!(ceil_symmetric(-2.1), -3.0);
        assert_eq!(ceil_symmetric_to(-1.231, 2.0), -1.24);
    }

    #[test]
    fn always_positive_round_truncates_after_adding_half() {
        let (integral, fraction) = always_positive_round(2.5);
        assert_eq!((integral, bits(fraction)), (3.0, bits(0.0)));
        let (integral, fraction) = always_positive_round(-2.5);
        assert_eq!((integral, bits(fraction)), (-2.0, bits(-0.0)));
        assert_eq!(always_positive_round_to(1.234_6, 3.0), 1.235);
    }

    #[test]
    fn multiples_keep_the_product_uncorrected() {
        assert_eq!(ceil_to_multiple(0.3, 0.1), 0.300_000_000_000_000_04);
        assert_eq!(floor_to_multiple(0.3, 0.1), 0.2);
        assert_eq!(ceil_to_multiple(7.0, 5.0), 10.0);
        assert_eq!(floor_to_multiple(-7.0, 5.0), -10.0);
        assert!(ceil_to_multiple(1.0, 0.0).is_nan());
    }

    #[test]
    fn triangular_is_n_times_n_plus_one_over_two() {
        assert_eq!(triangular(4.0), 10.0);
        assert_eq!(bits(triangular(-1.0)), bits(-0.0));
    }
}
