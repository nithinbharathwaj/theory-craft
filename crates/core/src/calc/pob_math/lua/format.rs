//! `tostring` and the `string.format` conversions PoB uses, formatted exactly as C does.
//!
//! `%g` and `tostring` take their digits from std's exact float formatting, which rounds the
//! binary value correctly with ties to even, as LuaJIT does for them; this module lays them out
//! in C's forms. `%.Nf` follows LuaJIT's own steps ([`fixed`]).

use super::fixed::fixed;

// Behaviour reference: LuaJIT 2.1 lj_strfmt.c, lj_strfmt_num.c (C99 printf forms) @ 0ed218c5

/// One `string.format` conversion of a number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Conversion {
    /// `%d`: the number truncated toward zero.
    Decimal,
    /// `%.Nf`: fixed point with `precision` digits after the point (`%.f` is precision 0).
    Fixed {
        /// Digits after the point.
        precision: u8,
    },
    /// `%g`: six significant digits, fixed or exponent form, trailing zeros removed.
    General,
    /// `%+g`: as `%g`, with a `+` before a number whose sign bit is clear; NaN has no sign.
    SignedGeneral,
    /// `%0NX`: uppercase hex of the number truncated to a 64-bit integer, zero-padded to `width`.
    UpperHex {
        /// The minimum number of digits.
        width: u8,
    },
}

impl Conversion {
    /// The conversion a format specifier such as `%.2f` or `%08X` names, or `None` for one PoB
    /// does not use.
    #[must_use]
    pub fn parse(spec: &str) -> Option<Self> {
        let body = spec.strip_prefix('%')?;
        if body == "d" {
            return Some(Self::Decimal);
        }
        match body {
            "g" => return Some(Self::General),
            "+g" => return Some(Self::SignedGeneral),
            _ => {}
        }
        if let Some(precision) = body.strip_prefix('.').and_then(|b| b.strip_suffix('f')) {
            let precision = if precision.is_empty() {
                0
            } else {
                small(precision)?
            };
            return Some(Self::Fixed { precision });
        }
        let width = body.strip_prefix('0')?.strip_suffix('X')?;
        Some(Self::UpperHex {
            width: small(width)?,
        })
    }
}

/// A precision or width: one or two decimal digits.
fn small(digits: &str) -> Option<u8> {
    let all_digits = !digits.is_empty() && digits.len() <= 2;
    if all_digits && digits.bytes().all(|b| b.is_ascii_digit()) {
        digits.parse().ok()
    } else {
        None
    }
}

/// `tostring(x)`: `x` formatted with `%.14g`, as LuaJIT does.
///
/// ```
/// use tc_core::calc::pob_math::lua::tostring;
///
/// assert_eq!(tostring(0.1 + 0.2), "0.3");
/// assert_eq!(tostring(1e15), "1e+15");
/// assert_eq!(tostring(-0.0), "-0");
/// ```
#[must_use]
pub fn tostring(x: f64) -> String {
    general(x, 14)
}

/// `string.format(spec, x)` for one numeric conversion.
///
/// `Decimal` truncates `x` to an `i64`; `UpperHex` first takes `2^64` off an `x` from `2^63` up.
/// A value then outside `[-2^63, 2^63)`, NaN or an infinity truncates to the pattern
/// `0x8000000000000000`, as x86-64's conversion yields: `-9223372036854775808` and
/// `8000000000000000`. Infinities and NaN
/// print as `inf`, `-inf` and `nan` in the float conversions.
#[must_use]
pub fn format(conversion: Conversion, x: f64) -> String {
    match conversion {
        Conversion::Decimal => truncated(x).to_string(),
        Conversion::Fixed { precision } => {
            non_finite(x).map_or_else(|| fixed(x, precision), str::to_owned)
        }
        Conversion::General => general(x, 6),
        Conversion::SignedGeneral => {
            let text = general(x, 6);
            if x.is_nan() || x.is_sign_negative() {
                text
            } else {
                std::format!("+{text}")
            }
        }
        Conversion::UpperHex { width } => {
            let width = usize::from(width);
            std::format!("{:0width$X}", unsigned_bits(x))
        }
    }
}

/// `x` truncated toward zero to an `i64`, as x86-64's `cvttsd2si` does: NaN, the infinities and
/// values outside `[-2^63, 2^63)` give `i64::MIN`.
fn truncated(x: f64) -> i64 {
    if !(-9_223_372_036_854_775_808.0..9_223_372_036_854_775_808.0).contains(&x) {
        return i64::MIN;
    }
    #[expect(
        clippy::cast_possible_truncation,
        reason = "x is in [-2^63, 2^63), checked above, where the cast truncates exactly as C's does"
    )]
    let value = x as i64;
    value
}

// Behaviour reference: LuaJIT 2.1 lj_strfmt.c lj_strfmt_putfnum_uint @ 0ed218c5

/// The 64-bit pattern `%X` prints: `x - 2^64` for an `x` from `2^63` up, else `x`, truncated.
fn unsigned_bits(x: f64) -> u64 {
    let wrapped = if x >= 9_223_372_036_854_775_808.0 {
        x - 18_446_744_073_709_551_616.0
    } else {
        x
    };
    truncated(wrapped).cast_unsigned()
}

fn non_finite(x: f64) -> Option<&'static str> {
    if x.is_nan() {
        Some("nan")
    } else if x.is_infinite() {
        Some(if x > 0.0 { "inf" } else { "-inf" })
    } else {
        None
    }
}

/// C's `%.Pg`: `P` significant digits, in fixed form when the decimal exponent `X` of the
/// rounded value is in `-4..P`, else in exponent form, without trailing zeros.
fn general(x: f64, significant: usize) -> String {
    if let Some(text) = non_finite(x) {
        return text.to_owned();
    }
    let scientific = std::format!("{x:.*e}", significant - 1);
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let (negative, mantissa) = match mantissa.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, mantissa),
    };
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let mut out = String::with_capacity(significant + 8);
    if negative {
        out.push('-');
    }
    let fixed = i32::try_from(significant).is_ok_and(|p| (-4..p).contains(&exponent));
    if fixed {
        out.push_str(&fixed_layout(&digits, exponent));
    } else {
        out.push_str(&trim_fraction(&insert_point(&digits, 1)));
        let sign = if exponent < 0 { '-' } else { '+' };
        out.push_str(&std::format!("e{sign}{:02}", exponent.unsigned_abs()));
    }
    out
}

/// `digits` (all significant, first non-zero) laid out in fixed form for decimal exponent
/// `exponent`, trailing fraction zeros removed.
fn fixed_layout(digits: &str, exponent: i32) -> String {
    let laid_out = match usize::try_from(exponent) {
        Ok(integral) => insert_point(digits, integral + 1),
        Err(_) => {
            let zeros = usize::try_from(exponent.unsigned_abs() - 1).unwrap_or(0);
            std::format!("0.{}{digits}", "0".repeat(zeros))
        }
    };
    trim_fraction(&laid_out)
}

/// `digits` with a point after the first `at`, or as they are when `at` covers them all.
fn insert_point(digits: &str, at: usize) -> String {
    match (digits.get(..at), digits.get(at..)) {
        (Some(integral), Some(fraction)) if !fraction.is_empty() => {
            std::format!("{integral}.{fraction}")
        }
        _ => digits.to_owned(),
    }
}

/// Removes trailing zeros after a point, then the point if nothing follows it.
fn trim_fraction(text: &str) -> String {
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        text.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversion_parse_accepts_the_inventoried_specifiers() {
        assert_eq!(Conversion::parse("%d"), Some(Conversion::Decimal));
        assert_eq!(Conversion::parse("%g"), Some(Conversion::General));
        assert_eq!(Conversion::parse("%+g"), Some(Conversion::SignedGeneral));
        assert_eq!(
            Conversion::parse("%.f"),
            Some(Conversion::Fixed { precision: 0 })
        );
        assert_eq!(
            Conversion::parse("%.4f"),
            Some(Conversion::Fixed { precision: 4 })
        );
        assert_eq!(
            Conversion::parse("%08X"),
            Some(Conversion::UpperHex { width: 8 })
        );
        for bad in [
            "d", "%x", "%5d", "%.f.", "%.100f", "%8X", "%.-1f", "%+", "%++g", "%+d",
        ] {
            assert_eq!(Conversion::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn tostring_uses_14_significant_digits() {
        let rows: &[(f64, &str)] = &[
            (1.0, "1"),
            (0.1, "0.1"),
            (123_456_789_012_345.0, "1.2345678901234e+14"),
            (99_999_999_999_999.5, "1e+14"),
            (0.0001, "0.0001"),
            (0.000_012_5, "1.25e-05"),
            (1e300, "1e+300"),
            (f64::NEG_INFINITY, "-inf"),
            (-f64::NAN, "nan"),
        ];
        for (x, want) in rows {
            assert_eq!(tostring(*x), *want, "{x}");
        }
    }

    #[test]
    fn integer_conversions_print_the_min_pattern_outside_their_domain() {
        let min = "-9223372036854775808";
        let two_63 = 9_223_372_036_854_775_808.0;
        for x in [
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            two_63,
            -two_63,
            -2.0 * two_63,
        ] {
            assert_eq!(format(Conversion::Decimal, x), min, "{x}");
        }
        assert_eq!(format(Conversion::Decimal, -1.0e300), min);
        let hex = Conversion::UpperHex { width: 2 };
        for x in [
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            3.0 * two_63,
            -two_63,
            -1.0e300,
        ] {
            assert_eq!(format(hex, x), "8000000000000000", "{x}");
        }
        assert_eq!(format(hex, 2.0 * two_63), "00");
    }

    #[test]
    fn format_lays_out_each_conversion_like_c() {
        let rows: &[(Conversion, f64, &str)] = &[
            (Conversion::Decimal, -2.9, "-2"),
            (Conversion::Decimal, -0.5, "0"),
            (Conversion::Fixed { precision: 2 }, 0.125, "0.12"),
            (Conversion::Fixed { precision: 2 }, 0.375, "0.38"),
            (Conversion::Fixed { precision: 1 }, -0.04, "-0.0"),
            (Conversion::Fixed { precision: 0 }, 2.5, "2"),
            (Conversion::Fixed { precision: 3 }, f64::INFINITY, "inf"),
            (Conversion::General, 100_000.0, "100000"),
            (Conversion::General, 1_000_000.0, "1e+06"),
            (Conversion::General, 0.000_123_456_7, "0.000123457"),
            (Conversion::SignedGeneral, 12.5, "+12.5"),
            (Conversion::SignedGeneral, 0.0, "+0"),
            (Conversion::SignedGeneral, -0.0, "-0"),
            (Conversion::SignedGeneral, -3.0, "-3"),
            (Conversion::SignedGeneral, 1_000_000.0, "+1e+06"),
            (Conversion::SignedGeneral, f64::INFINITY, "+inf"),
            (Conversion::SignedGeneral, f64::NEG_INFINITY, "-inf"),
            (Conversion::SignedGeneral, -f64::NAN, "nan"),
            (Conversion::UpperHex { width: 2 }, 10.0, "0A"),
            (
                Conversion::UpperHex { width: 8 },
                4_294_967_295.0,
                "FFFFFFFF",
            ),
            (Conversion::UpperHex { width: 2 }, -1.0, "FFFFFFFFFFFFFFFF"),
            (
                Conversion::UpperHex { width: 2 },
                18_446_744_073_709_549_568.0,
                "FFFFFFFFFFFFF800",
            ),
        ];
        for (conversion, x, want) in rows {
            assert_eq!(format(*conversion, *x), *want, "{conversion:?} {x}");
        }
    }
}
