//! Finite numbers in C's `%.17g` format, as LuaJIT's `string.format("%.17g", x)` writes them.

/// `%.17g`'s precision: 17 significant digits identify every finite `f64`. The `{:.16e}` format
/// below writes the same number of digits.
const PRECISION: i32 = 17;

/// Appends finite, non-zero `x` to `out` exactly as `%.17g` formats it.
///
/// `%.17g` rounds to 17 significant digits (ties to even, like Rust's exact formatting), drops
/// trailing zeros and a bare decimal point, and uses an exponent of at least two digits when the
/// decimal exponent `e` is outside `-4 <= e < 17`.
pub(super) fn push_g17(x: f64, out: &mut String) {
    let scientific = format!("{:.16e}", x.abs());
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let digits = digits.trim_end_matches('0');
    if x.is_sign_negative() {
        out.push('-');
    }
    if (-4..PRECISION).contains(&exponent) {
        push_fixed(digits, exponent, out);
    } else {
        push_exponential(digits, exponent, out);
    }
}

/// `ddd.ddd` or `0.000ddd`, where `digits` are the significant digits and `exponent` is the
/// decimal exponent of the first one.
fn push_fixed(digits: &str, exponent: i32, out: &mut String) {
    if exponent < 0 {
        out.push_str("0.");
        (1..-exponent).for_each(|_| out.push('0'));
        out.push_str(digits);
        return;
    }
    let mut count = 0;
    for digit in digits.chars() {
        if count == exponent + 1 {
            out.push('.');
        }
        out.push(digit);
        count += 1;
    }
    (count..=exponent).for_each(|_| out.push('0'));
}

/// `d.ddde±XX`.
fn push_exponential(digits: &str, exponent: i32, out: &mut String) {
    let mut chars = digits.chars();
    out.extend(chars.next());
    let rest = chars.as_str();
    if !rest.is_empty() {
        out.push('.');
        out.push_str(rest);
    }
    let sign = if exponent < 0 { '-' } else { '+' };
    out.push_str(&format!("e{sign}{:02}", exponent.unsigned_abs()));
}
