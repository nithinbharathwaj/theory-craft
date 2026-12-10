//! `tonumber`: LuaJIT's number scanner, and the C library's `strtoul` for other bases.

/// A Lua value as `tonumber` sees it. Strings are bytes, as Lua strings are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Scalar<'a> {
    /// `nil`.
    Nil,
    /// `true` or `false`.
    Boolean(bool),
    /// A number.
    Number(f64),
    /// A string.
    String(&'a [u8]),
}

/// The base of [`tonumber_in_base`]: an integer in `2..=36`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Radix(u32);

impl Radix {
    /// The radix `base`, or `None` outside `2..=36`, where Lua raises an error.
    #[must_use]
    pub fn new(base: u32) -> Option<Self> {
        (2..=36).contains(&base).then_some(Self(base))
    }
}

// Behaviour reference: LuaJIT 2.1 lib_base.c tonumber, lj_strscan.c lj_strscan_scan @ 0ed218c5

/// `tonumber(value)`: a number as it is, a string scanned as a Lua number literal, and `None`
/// for anything else.
///
/// A string may have C whitespace around it and a sign, and holds a decimal number, a hex number
/// (`0x`, with an optional fraction and `p` exponent), a binary integer (`0b`), or `inf`,
/// `infinity` or `nan` in any case. Decimal and hex values are correctly rounded.
///
/// ```
/// use tc_core::calc::pob_math::lua::{Scalar, tonumber};
///
/// assert_eq!(tonumber(Scalar::String(b" 0x1p-2\n")), Some(0.25));
/// assert_eq!(tonumber(Scalar::String(b"12abc")), None);
/// assert_eq!(tonumber(Scalar::Boolean(true)), None);
/// ```
#[must_use]
pub fn tonumber(value: Scalar<'_>) -> Option<f64> {
    match value {
        Scalar::Number(x) => Some(x),
        Scalar::String(text) => scan(text),
        Scalar::Nil | Scalar::Boolean(_) => None,
    }
}

/// `tonumber(text, base)`. Base 10 scans like [`tonumber`]; any other base reads an unsigned
/// integer the way C's `strtoul` does, after optional whitespace and one sign.
///
/// Digits are case-insensitive, base 16 accepts a `0x` prefix, a value above `2^64 - 1`
/// saturates there, and only whitespace may follow the digits (or a NUL byte, where C stops
/// reading).
#[must_use]
pub fn tonumber_in_base(text: &[u8], radix: Radix) -> Option<f64> {
    if radix.0 == 10 {
        return scan(text);
    }
    let (negative, rest) = sign(skip_space(text));
    if !rest.first().is_some_and(u8::is_ascii_alphanumeric) {
        return None;
    }
    let (value, rest) = strtoul(rest, radix.0)?;
    let rest = skip_space(rest);
    if !rest.first().is_none_or(|&byte| byte == 0) {
        return None;
    }
    let value = u64_to_f64(value);
    Some(if negative { -value } else { value })
}

/// C's `strtoul` from a digit: the saturated value and the bytes after it, or `None` when no
/// digit is read.
fn strtoul(text: &[u8], base: u32) -> Option<(u64, &[u8])> {
    let text = match text {
        [b'0', b'x' | b'X', rest @ ..]
            if base == 16 && rest.first().is_some_and(u8::is_ascii_hexdigit) =>
        {
            rest
        }
        _ => text,
    };
    let digits = text
        .iter()
        .take_while(|&&byte| char::from(byte).is_digit(base))
        .count();
    if digits == 0 {
        return None;
    }
    let (digits, rest) = text.split_at(digits);
    let value = digits.iter().fold(0u64, |value, &byte| {
        let digit = char::from(byte).to_digit(base).map_or(0, u64::from);
        value
            .checked_mul(u64::from(base))
            .and_then(|value| value.checked_add(digit))
            .unwrap_or(u64::MAX)
    });
    Some((value, rest))
}

/// LuaJIT's whitespace: tab, line feed, vertical tab, form feed, carriage return and space.
fn is_space(byte: u8) -> bool {
    matches!(byte, b'\t' | b'\n' | 0x0B | 0x0C | b'\r' | b' ')
}

fn skip_space(text: &[u8]) -> &[u8] {
    let start = text.iter().take_while(|&&byte| is_space(byte)).count();
    text.get(start..).unwrap_or_default()
}

fn sign(text: &[u8]) -> (bool, &[u8]) {
    match text {
        [b'-', rest @ ..] => (true, rest),
        [b'+', rest @ ..] => (false, rest),
        _ => (false, text),
    }
}

/// A string as a Lua number literal, or `None`.
fn scan(text: &[u8]) -> Option<f64> {
    let trimmed = skip_space(text);
    let end = trimmed.len() - trimmed.iter().rev().take_while(|&&b| is_space(b)).count();
    let body = trimmed.get(..end)?;
    let (negative, unsigned) = sign(body);
    let magnitude = match unsigned {
        [b'0', b'x' | b'X', digits @ ..] => scan_hex(digits)?,
        [b'0', b'b' | b'B', digits @ ..] => scan_binary(digits)?,
        [first, ..] if first.is_ascii_digit() || *first == b'.' => scan_decimal(unsigned)?,
        _ => scan_word(unsigned)?,
    };
    Some(if negative { -magnitude } else { magnitude })
}

/// `inf`, `infinity` or `nan`, in any case.
fn scan_word(text: &[u8]) -> Option<f64> {
    let word = text.to_ascii_lowercase();
    match word.as_slice() {
        b"inf" | b"infinity" => Some(f64::INFINITY),
        b"nan" => Some(f64::NAN),
        _ => None,
    }
}

/// The exponents LuaJIT reads: up to `2^20` in magnitude.
const MAX_EXPONENT: u32 = 1 << 20;

/// A decimal literal: digits with at most one `.`, at least one digit, then an optional exponent
/// below [`MAX_EXPONENT`]. The value comes from the correctly rounded std parser.
fn scan_decimal(text: &[u8]) -> Option<f64> {
    let mantissa_len = text
        .iter()
        .take_while(|&&byte| byte.is_ascii_digit() || byte == b'.')
        .count();
    let (mantissa, exponent) = text.split_at(mantissa_len);
    let dots = mantissa.iter().filter(|&&byte| byte == b'.').count();
    if dots > 1 || mantissa.len() == dots || fraction_too_long(mantissa) {
        return None;
    }
    if let [b'e' | b'E', rest @ ..] = exponent {
        exponent_value(rest)?;
    } else if !exponent.is_empty() {
        return None;
    }
    std::str::from_utf8(text).ok()?.parse().ok()
}

/// Whether LuaJIT rejects `mantissa` for its fraction: it has a non-zero digit, and its fraction
/// without trailing zeros is [`MAX_EXPONENT`] digits or longer.
fn fraction_too_long(mantissa: &[u8]) -> bool {
    let Some(dot) = mantissa.iter().position(|&byte| byte == b'.') else {
        return false;
    };
    let fraction = mantissa.get(dot + 1..).unwrap_or_default();
    let kept = fraction.len() - fraction.iter().rev().take_while(|&&b| b == b'0').count();
    u32::try_from(kept).map_or(true, |kept| kept >= MAX_EXPONENT)
        && mantissa.iter().any(|&byte| byte != b'0' && byte != b'.')
}

/// An exponent after its `e` or `p`: a sign, then digits below [`MAX_EXPONENT`].
fn exponent_value(text: &[u8]) -> Option<i32> {
    let (negative, digits) = sign(text);
    if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let value = digits.iter().try_fold(0u32, |value, &byte| {
        let value = value * 10 + u32::from(byte - b'0');
        (value < MAX_EXPONENT).then_some(value)
    })?;
    let value = i32::try_from(value).ok()?;
    Some(if negative { -value } else { value })
}

/// A binary integer after its `0b`: at least one digit, at most 64 after leading zeros.
fn scan_binary(text: &[u8]) -> Option<f64> {
    if text.is_empty() || !text.iter().all(|&b| b == b'0' || b == b'1') {
        return None;
    }
    let significant = text.get(text.iter().take_while(|&&b| b == b'0').count()..)?;
    if significant.len() > 64 {
        return None;
    }
    let value = significant
        .iter()
        .fold(0u64, |value, &byte| (value << 1) | u64::from(byte - b'0'));
    Some(u64_to_f64(value))
}

/// A hex literal after its `0x`: hex digits with at most one `.`, at least one digit, then an
/// optional binary exponent `p`.
fn scan_hex(text: &[u8]) -> Option<f64> {
    let mantissa_len = text
        .iter()
        .take_while(|&&byte| byte.is_ascii_hexdigit() || byte == b'.')
        .count();
    let (mantissa, exponent) = text.split_at(mantissa_len);
    let dots = mantissa.iter().filter(|&&byte| byte == b'.').count();
    if dots > 1 || mantissa.len() == dots || fraction_too_long(mantissa) {
        return None;
    }
    let mut exponent = match exponent {
        [] => 0,
        [b'p' | b'P', rest @ ..] => exponent_value(rest)?,
        _ => return None,
    };
    let (integral, fraction) = match mantissa.iter().position(|&byte| byte == b'.') {
        Some(dot) => mantissa.split_at(dot),
        None => (mantissa, &[][..]),
    };
    let fraction = fraction.get(1..).unwrap_or_default();
    let fraction_digits = i32::try_from(fraction.len()).ok()?;
    exponent = exponent.checked_sub(fraction_digits.checked_mul(4)?)?;
    let digits = integral
        .iter()
        .chain(fraction)
        .skip_while(|&&byte| byte == b'0');
    let (mut bits, mut sticky) = (0u64, false);
    for &byte in digits {
        let digit = char::from(byte).to_digit(16).map_or(0, u64::from);
        if bits >> 60 == 0 {
            bits = (bits << 4) | digit;
        } else {
            sticky |= digit != 0;
            exponent = exponent.checked_add(4)?;
        }
    }
    Some(scaled(bits | u64::from(sticky), exponent))
}

// Behaviour reference: LuaJIT 2.1 lj_strscan.c strscan_double @ 0ed218c5

/// `bits * 2^exponent`, rounded to nearest even once, including into the subnormal range.
/// `bits` carries a sticky low bit for any non-zero digits dropped from it.
fn scaled(bits: u64, exponent: i32) -> f64 {
    let (mut bits, mut exponent) = (bits, exponent);
    if bits >> 62 != 0 {
        bits = (bits >> 2) | (bits & 3);
        exponent += 2;
    }
    let top_bit = 63 - i32::try_from(bits.leading_zeros()).unwrap_or(63);
    if bits != 0 && exponent <= -1075 && (-1075..=-1023).contains(&(top_bit + exponent)) {
        let shift = u32::try_from(-1075 - exponent).unwrap_or(0);
        let half = 1u64.checked_shl(shift).unwrap_or(0);
        if bits & half != 0 && bits & (3 * half - 1) != 0 {
            bits += 2 * half;
        }
        bits &= !(2 * half).wrapping_sub(1);
    }
    libm::scalbn(u64_to_f64(bits), exponent)
}

/// `value` rounded to the nearest double, ties to even, as C's `(double)` conversion does.
fn u64_to_f64(value: u64) -> f64 {
    value as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(s: &str) -> Option<f64> {
        tonumber(Scalar::String(s.as_bytes()))
    }

    fn based(s: &str, base: u32) -> Option<f64> {
        tonumber_in_base(s.as_bytes(), Radix::new(base).unwrap())
    }

    #[test]
    fn tonumber_non_strings() {
        assert_eq!(tonumber(Scalar::Number(-0.5)), Some(-0.5));
        assert_eq!(tonumber(Scalar::Nil), None);
        assert_eq!(tonumber(Scalar::Boolean(false)), None);
    }

    #[test]
    fn tonumber_strings_follow_the_lua_literal_grammar() {
        let rows: &[(&str, Option<f64>)] = &[
            ("\t 12 \r\n\x0b\x0c", Some(12.0)),
            ("+1", Some(1.0)),
            ("1.", Some(1.0)),
            ("-.5", Some(-0.5)),
            ("1E5", Some(100_000.0)),
            ("0x1P+4", Some(16.0)),
            ("-0x10", Some(-16.0)),
            ("0x.8", Some(0.5)),
            ("0b101", Some(5.0)),
            ("1e1000000", Some(f64::INFINITY)),
            ("0e1000000", Some(0.0)),
            ("1e-400", Some(0.0)),
            ("-Infinity", Some(f64::NEG_INFINITY)),
            ("", None),
            (".", None),
            ("5e", None),
            ("0x", None),
            ("1 2", None),
            ("--1", None),
            ("1_000", None),
            ("1e1048576", None),
            ("0b102", None),
            ("1\0", None),
            ("\u{a0}5", None),
            ("infinityx", None),
        ];
        for (input, want) in rows {
            assert_eq!(text(input), *want, "{input:?}");
        }
        assert!(text(" -nan ").unwrap().is_nan());
        assert_eq!(text("-0").unwrap().to_bits(), (-0.0f64).to_bits());
    }

    #[test]
    fn tonumber_rejects_fractions_of_2_pow_20_significant_digits() {
        let zeros = |n: usize| "0".repeat(n);
        let limit = 1 << 20;
        for prefix in ["0.", "0x0.", "7.", "0x7."] {
            let at_limit = format!("{prefix}{}1", zeros(limit - 1));
            assert_eq!(text(&at_limit), None, "{prefix}");
            let below = format!("{prefix}{}1", zeros(limit - 2));
            assert!(text(&below).is_some(), "{prefix}");
        }
        assert_eq!(text(&format!("1.{}", zeros(limit))), Some(1.0));
        assert_eq!(text(&format!("0.{}", zeros(limit))), Some(0.0));
        assert_eq!(text(&format!("0x1.{}", zeros(limit))), Some(1.0));
    }

    #[test]
    fn tonumber_hex_rounds_once_with_sticky_digits() {
        assert_eq!(
            text("0x7fffffffffffffff"),
            Some(9_223_372_036_854_775_808.0)
        );
        assert_eq!(text("0x20000000000001"), Some(9_007_199_254_740_992.0));
        let above_tie = text("0x20000000000002").unwrap() * 268_435_456.0;
        assert_eq!(text("0x200000000000010000001"), Some(above_tie));
        assert_eq!(text("0x1p-1075"), Some(0.0));
        assert_eq!(text("0x1.8p-1074"), Some(f64::from_bits(2)));
    }

    #[test]
    fn tonumber_in_base_reads_like_strtoul() {
        let rows: &[(&str, u32, Option<f64>)] = &[
            ("ff", 16, Some(255.0)),
            ("0x1F", 16, Some(31.0)),
            (" -z ", 36, Some(-35.0)),
            ("101", 2, Some(5.0)),
            ("0x10", 10, Some(16.0)),
            (
                "fffffffffffffffffff",
                16,
                Some(18_446_744_073_709_551_616.0),
            ),
            ("7\0junk", 16, Some(7.0)),
            ("0x", 16, None),
            ("12", 2, None),
            ("- 1", 16, None),
            ("", 16, None),
        ];
        for (input, base, want) in rows {
            assert_eq!(based(input, *base), *want, "{input:?} in base {base}");
        }
    }

    #[test]
    fn radix_accepts_2_through_36() {
        assert!(Radix::new(1).is_none());
        assert!(Radix::new(2).is_some());
        assert!(Radix::new(36).is_some());
        assert!(Radix::new(37).is_none());
    }
}
