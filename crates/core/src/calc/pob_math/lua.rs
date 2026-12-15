//! Lua's number primitives, with the results PoB's LuaJIT gives bit for bit.
//!
//! Lua numbers are `f64`. The `bit` library works on 32-bit integers, so [`tobit`] maps a number
//! to an `i32`; `bit.band`, `bit.bor`, `bit.bxor` and `bit.bnot` are then Rust's `&`, `|`, `^`
//! and `!` on the results, folded left over their arguments, and a result goes back to Lua as
//! `f64::from`. Lua's `+`, `-`, `*`, `/` and unary `-` are Rust's `f64` operators.
//!
//! The L0 numerics corpus (crosscheck §8.1) checks every function here against LuaJIT.

// Behaviour reference: LuaJIT 2.1 lib_math.c, lib_bit.c, lj_vmmath.c (PoB test image) @ 0ed218c5

use super::musl;

mod fixed;
mod format;
mod tonumber;

pub use format::{Conversion, format, tostring};
pub use tonumber::{Radix, Scalar, tonumber, tonumber_in_base};

/// `2^32`, the split point of PoB's 53-bit flag helpers.
const TWO_32: f64 = 4_294_967_296.0;

/// The high-word mask of PoB's flag helpers: 21 bits above the low 32 make 53.
const HIGH_MASK_53: i32 = 0x1F_FFFF;

/// `math.floor`: the largest integer not above `x`; `-0.5` gives `-1` and `-0` stays `-0`.
#[must_use]
pub fn floor(x: f64) -> f64 {
    x.floor()
}

/// `math.ceil`: the smallest integer not below `x`; `-0.5` gives `-0`.
#[must_use]
pub fn ceil(x: f64) -> f64 {
    x.ceil()
}

/// `math.abs`: `x` with its sign bit cleared.
#[must_use]
pub fn abs(x: f64) -> f64 {
    x.abs()
}

/// `math.modf`: the integral and the fractional part of `x`, both with the sign of `x`.
///
/// An infinity splits into itself and a zero of its sign, as C's `modf` does.
///
/// ```
/// use tc_core::calc::pob_math::lua::modf;
///
/// assert_eq!(modf(-2.5), (-2.0, -0.5));
/// assert!(modf(-3.0).1.is_sign_negative());
/// ```
#[must_use]
pub fn modf(x: f64) -> (f64, f64) {
    let integral = x.trunc();
    let fraction = if x.is_infinite() { 0.0 } else { x - integral };
    (integral, fraction.copysign(x))
}

// Behaviour reference: LuaJIT 2.1 vm_x64.dasc ff_math_min, ff_math_max (minsd, maxsd) @ 0ed218c5

/// `math.min` of two numbers. More arguments fold left: `min(min(a, b), c)`.
///
/// It keeps `a` only when `a < b`, so a NaN in second place wins, a NaN in first place loses,
/// and `min(0, -0)` is `-0`.
#[must_use]
pub fn min(a: f64, b: f64) -> f64 {
    if a < b { a } else { b }
}

/// `math.max` of two numbers. More arguments fold left: `max(max(a, b), c)`.
///
/// It keeps `a` only when `a > b`, so `max(1, NaN)` is NaN, `max(NaN, 1)` is `1` and
/// `max(0, -0)` is `-0`.
#[must_use]
pub fn max(a: f64, b: f64) -> f64 {
    if a > b { a } else { b }
}

/// `math.sqrt`: the correctly rounded square root.
#[must_use]
pub fn sqrt(x: f64) -> f64 {
    x.sqrt()
}

// Behaviour reference: LuaJIT 2.1 lib_math.c math_sin, math_cos, math_atan2 (C library) @ 868135ae

/// `math.sin`: musl's `sin`, which is not always correctly rounded, so glibc can differ in the
/// last bit.
#[must_use]
pub fn sin(x: f64) -> f64 {
    libm::sin(x)
}

/// `math.cos`: musl's `cos`, as [`sin`] is musl's `sin`.
#[must_use]
pub fn cos(x: f64) -> f64 {
    libm::cos(x)
}

/// `math.tan`: musl's `tan`, as [`sin`] is musl's `sin`.
#[must_use]
pub fn tan(x: f64) -> f64 {
    libm::tan(x)
}

// Behaviour reference: LuaJIT 2.1 lib_math.c math_rad (LJLIB_PUSH of pi / 180) @ 868135ae

/// `math.rad`: `x` times `pi / 180` rounded to a double, one multiplication.
#[must_use]
pub fn rad(x: f64) -> f64 {
    x * 0.017_453_292_519_943_295
}

/// `math.atan2(y, x)`: musl's `atan2`, the angle of the point `(x, y)` in `[-pi, pi]`.
#[must_use]
pub fn atan2(y: f64, x: f64) -> f64 {
    libm::atan2(y, x)
}

// Behaviour reference: LuaJIT 2.1 lj_vmmath.c lj_vm_foldarith § IR_POW (C library pow) @ 0ed218c5

/// `math.pow(x, y)` and `x ^ y`.
#[must_use]
pub fn pow(x: f64, y: f64) -> f64 {
    musl::pow(x, y)
}

/// `math.log(x)`: the natural logarithm.
#[must_use]
pub fn log(x: f64) -> f64 {
    musl::log(x)
}

// Behaviour reference: LuaJIT 2.1 lib_math.c math_log § two arguments @ 0ed218c5

/// `math.log(x, base)`, computed as LuaJIT does: `log2(x) * (1 / log2(base))`, which can differ
/// from `log(x) / log(base)` in the last bit.
#[must_use]
pub fn log_base(x: f64, base: f64) -> f64 {
    musl::log2(x) * (1.0 / musl::log2(base))
}

// Behaviour reference: LuaJIT 2.1 lj_vmmath.c lj_vm_foldarith § IR_MOD @ 0ed218c5

/// Lua's `a % b`: `a - floor(a / b) * b`, so the result takes the sign of `b`.
///
/// It is not `f64::rem_euclid` or C's `fmod`: `5.5 % -2` is `-0.5`, and an infinite `b` gives
/// NaN because `0 * inf` does.
#[must_use]
pub fn modulo(a: f64, b: f64) -> f64 {
    a - floor(a / b) * b
}

// Behaviour reference: LuaJIT 2.1 lj_obj.h lj_num2bit @ 0ed218c5

/// `bit.tobit`: the low 32 bits of `x` rounded to an integer (ties to even), as an `i32`.
///
/// LuaJIT adds `2^52 + 2^51` so the integer lands in the low word of the sum. That is exact for
/// `|x| < 2^51`, the domain where LuaJIT defines bit operations; outside it the result is
/// LuaJIT's all the same.
#[must_use]
pub fn tobit(x: f64) -> i32 {
    let low_word = (x + 6_755_399_441_055_744.0).to_bits() & 0xFFFF_FFFF;
    let bits = low_word as u32;
    bits.cast_signed()
}

/// `bit.lshift(x, n)` on [`tobit`] values: `x` shifted left by `n mod 32`, bits beyond 32 lost.
#[must_use]
pub fn lshift(x: i32, n: i32) -> i32 {
    x.wrapping_shl(n.cast_unsigned())
}

/// `bit.rshift(x, n)` on [`tobit`] values: a logical shift right by `n mod 32`, filling with
/// zeros.
#[must_use]
pub fn rshift(x: i32, n: i32) -> i32 {
    x.cast_unsigned()
        .wrapping_shr(n.cast_unsigned())
        .cast_signed()
}

// Behaviour reference: Data/Global.lua and2, or2, AND64, OR64, NOT64 @ 0ed218c5

/// PoB's `AND64(a, b)` on 53-bit flag sets. More arguments fold left; one argument is returned
/// as it is.
#[must_use]
pub fn and64(a: f64, b: f64) -> f64 {
    flag_op(a, b, |x, y| x & y)
}

/// PoB's `OR64(a, b)` on 53-bit flag sets. More arguments fold left; one argument is returned as
/// it is.
///
/// The low word is combined as a signed 32-bit value, so bit 31 comes back negative, as it does
/// in PoB: `or64(2^31, 0)` is `-2^31`.
#[must_use]
pub fn or64(a: f64, b: f64) -> f64 {
    flag_op(a, b, |x, y| x | y)
}

/// PoB's `NOT64(a)`: the complement of a 53-bit flag set, with an unsigned low word.
#[must_use]
pub fn not64(a: f64) -> f64 {
    let (high, low) = split(a);
    let high = !high & HIGH_MASK_53;
    f64::from(high) * TWO_32 + f64::from((!low).cast_unsigned())
}

/// Combines the high and the low words of `a` and `b` with `op`, then joins them again with the
/// high word cut to 21 bits and the low word read as signed.
fn flag_op(a: f64, b: f64, op: impl Fn(i32, i32) -> i32) -> f64 {
    let (a_high, a_low) = split(a);
    let (b_high, b_low) = split(b);
    let high = op(a_high, b_high) & HIGH_MASK_53;
    f64::from(high) * TWO_32 + f64::from(op(a_low, b_low))
}

/// The high and low 32-bit words of a flag set, as PoB splits it: `floor(a / 2^32)` and
/// `a % 2^32`, each through [`tobit`].
fn split(a: f64) -> (i32, i32) {
    (tobit(floor(a / TWO_32)), tobit(modulo(a, TWO_32)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bits(x: f64) -> u64 {
        x.to_bits()
    }

    #[test]
    fn floor_ceil_keep_the_sign_of_zero() {
        assert_eq!(bits(floor(-0.0)), bits(-0.0));
        assert_eq!(floor(-0.5), -1.0);
        assert_eq!(bits(ceil(-0.5)), bits(-0.0));
        assert_eq!(ceil(0.5), 1.0);
    }

    #[test]
    fn modf_splits_with_the_sign_of_x() {
        assert_eq!(modf(2.5), (2.0, 0.5));
        assert_eq!(bits(modf(-3.0).1), bits(-0.0));
        assert_eq!(bits(modf(-0.0).0), bits(-0.0));
        let (integral, fraction) = modf(f64::NEG_INFINITY);
        assert_eq!(integral, f64::NEG_INFINITY);
        assert_eq!(bits(fraction), bits(-0.0));
        let (integral, fraction) = modf(f64::NAN);
        assert!(integral.is_nan() && fraction.is_nan());
    }

    #[test]
    fn min_max_keep_the_first_argument_only_when_strictly_better() {
        assert_eq!(bits(max(0.0, -0.0)), bits(-0.0));
        assert_eq!(bits(min(-0.0, 0.0)), bits(0.0));
        assert!(max(1.0, f64::NAN).is_nan());
        assert_eq!(max(f64::NAN, 1.0), 1.0);
        assert!(min(1.0, f64::NAN).is_nan());
        assert_eq!(min(f64::NAN, 1.0), 1.0);
        assert_eq!(max(2.0, 1.0), 2.0);
        assert_eq!(min(2.0, 1.0), 1.0);
    }

    #[test]
    fn modulo_is_floored_with_the_sign_of_the_divisor() {
        assert_eq!(modulo(5.5, 2.0), 1.5);
        assert_eq!(modulo(5.5, -2.0), -0.5);
        assert_eq!(modulo(-5.5, 2.0), 0.5);
        assert!(modulo(5.0, f64::INFINITY).is_nan());
        assert!(modulo(5.0, 0.0).is_nan());
    }

    #[test]
    fn log_base_goes_through_log2() {
        assert_eq!(log_base(8.0, 2.0), 3.0);
        assert_eq!(log_base(1000.0, 10.0), 3.0);
        let (x, base) = (0x3fa5_da5f_570d_c112, 0x3fee_a76a_bd32_094b);
        let got = log_base(f64::from_bits(x), f64::from_bits(base));
        assert_eq!(bits(got), 0x4052_592e_f8a1_772b);
        assert_eq!(log(1.0), 0.0);
        assert_eq!(pow(2.0, 10.0), 1024.0);
        assert_eq!(sqrt(2.25), 1.5);
        assert_eq!(bits(abs(-0.0)), bits(0.0));
    }

    #[test]
    #[expect(
        clippy::approx_constant,
        reason = "0.78539816339745 is a tree angle as PoB's data writes it, not pi / 4"
    )]
    fn sin_cos_match_musl_where_glibc_differs() {
        assert_eq!(bits(cos(0.785_398_163_397_45)), 0x3fe6_a09e_667f_3bc2);
        assert_eq!(bits(sin(3.926_990_816_987_2)), 0xbfe6_a09e_667f_3ac4);
        assert_eq!(bits(cos(2.487_094_184_091_9)), 0xbfe9_6326_8b57_2425);
    }

    #[test]
    fn tobit_wraps_to_32_bits_and_rounds_ties_to_even() {
        assert_eq!(tobit(2_147_483_648.0), i32::MIN);
        assert_eq!(tobit(4_294_967_297.0), 1);
        assert_eq!(tobit(-1.0), -1);
        assert_eq!(tobit(2.5), 2);
        assert_eq!(tobit(3.5), 4);
        assert_eq!(tobit(-0.0), 0);
    }

    #[test]
    fn shifts_use_the_count_mod_32() {
        assert_eq!(lshift(1, 31), i32::MIN);
        assert_eq!(lshift(1, 33), 2);
        assert_eq!(lshift(3, -1), i32::MIN);
        assert_eq!(rshift(-1, 28), 15);
        assert_eq!(rshift(-1, 32), -1);
    }

    #[test]
    fn flag_ops_keep_53_bits_and_a_signed_low_word() {
        let two_31 = 2_147_483_648.0;
        let top = 4_503_599_627_370_496.0;
        assert_eq!(or64(two_31, 0.0), -two_31);
        assert_eq!(or64(top, 1.0), top + 1.0);
        assert_eq!(and64(top + 3.0, top + 6.0), top + 2.0);
        assert_eq!(and64(TWO_32 + 1.0, 1.0), 1.0);
        assert_eq!(not64(0.0), 9_007_199_254_740_991.0);
        assert_eq!(not64(9_007_199_254_740_991.0), 0.0);
    }
}
