//! `%.Nf` exactly as PoB's LuaJIT prints it, including its output for tiny numbers.
//!
//! LuaJIT converts the double to a decimal held in a ring of 64 limbs of nine digits each. The
//! integral limbs count up from index 0 and the fractional limbs down from index 63. A tiny
//! number can need more fractional limbs than the ring holds, so they overwrite the integral
//! limbs; LuaJIT then prints those as the integral part, and `%.0f` of the smallest subnormal is
//! `906459072`. C and std print `0`. Whether a value is affected depends on its exponent, its
//! mantissa and the precision: in PoB's test image every value from `2^-506` up prints correctly,
//! the largest affected one found is `0x1.fffffffffffffp-507`, and `%.0f` of `2^-k` is still `0`
//! up to `k = 560`. The L0 corpus pins this, so it is reproduced here with LuaJIT's own steps,
//! which give the correctly rounded result everywhere else.

// Behaviour reference: LuaJIT 2.1 lj_strfmt_num.c lj_strfmt_wfnum § %f, before the guard for
// shifts of 512 or more in its division by 2^k (PoB test image) @ 0ed218c5

/// Limbs in the ring.
const LIMBS: usize = 64;
/// One limb holds a value below `10^9`.
const LIMB: u32 = 1_000_000_000;
/// The largest shift of one multiplication step.
const MAX_SHIFT: u32 = 29;
/// `10^n - 1` for `n` in `0..=9`, and `u32::MAX`.
const POWERS_MINUS_ONE: [u32; 11] = [
    0,
    9,
    99,
    999,
    9_999,
    99_999,
    999_999,
    9_999_999,
    99_999_999,
    999_999_999,
    u32::MAX,
];

/// The ring of limbs, its top integral limb `hi` and its lowest fractional limb `lo` (0 when
/// there is no fraction).
struct Ring {
    limbs: [u32; LIMBS],
    hi: usize,
    lo: usize,
}

fn wrap(index: usize) -> usize {
    index % LIMBS
}

fn prev(index: usize) -> usize {
    wrap(index + LIMBS - 1)
}

impl Ring {
    fn get(&self, index: usize) -> u32 {
        self.limbs.get(wrap(index)).copied().unwrap_or(0)
    }

    fn set(&mut self, index: usize, value: u32) {
        if let Some(limb) = self.limbs.get_mut(wrap(index)) {
            *limb = value;
        }
    }

    /// Multiplies the integral limbs by `2^k` and adds `carry`.
    fn mul2k(&mut self, k: u32, carry: u32) {
        let mut carry = carry;
        let mut k = k;
        while k > 0 {
            let step = k.min(MAX_SHIFT);
            for i in 0..=self.hi {
                let value = (u64::from(self.get(i)) << step) | u64::from(carry);
                carry = u32::try_from(value / u64::from(LIMB)).unwrap_or(0);
                let rest = value - u64::from(carry) * u64::from(LIMB);
                self.set(i, u32::try_from(rest).unwrap_or(0));
            }
            if carry != 0 {
                self.hi += 1;
                self.set(self.hi, carry);
                carry = 0;
            }
            k -= step;
        }
    }

    /// Divides the integral limbs by `2^k`, growing fractional limbs down from index 63, with no
    /// bound on how far they grow. Sets `lo`; keeps `hi` as the caller's view, which is what
    /// makes tiny numbers print the overwritten limbs.
    fn div2k(&mut self, k: u32) {
        let (mut hi, mut lo, mut k) = (self.hi, 0, k);
        if hi == 0 {
            let top = self.get(0);
            if top == 0 {
                return;
            }
            let shift = top.trailing_zeros();
            if shift >= k {
                self.set(0, top >> k);
                return;
            }
            self.set(0, top >> shift);
            k -= shift;
        }
        while k > 0 {
            let step = k.min(9);
            let (mask, mul) = ((1u32 << step) - 1, LIMB >> step);
            let (mut i, mut carry) = (hi, 0u32);
            loop {
                let value = self.get(i);
                self.set(i, (value >> step).wrapping_add(carry));
                carry = (value & mask).wrapping_mul(mul);
                if i == lo {
                    break;
                }
                i = prev(i);
            }
            if carry != 0 {
                lo = prev(lo);
                self.set(lo, carry);
            }
            if step == 9 && self.get(hi) == 0 {
                hi = prev(hi);
            }
            k -= step;
        }
        self.lo = lo;
    }

    /// The limb and digit (0 = most significant of nine) of decimal place `e`, `10^e`.
    fn place(e: i32) -> (usize, usize, u32) {
        let limb = if e >= 0 { e / 9 } else { (e - 8) / 9 };
        let digit = 8 - (e - limb * 9);
        let power = POWERS_MINUS_ONE
            .get(usize::try_from(e - limb * 9).unwrap_or(0))
            .map_or(0, |p| p.wrapping_add(1));
        let index = usize::try_from(limb.rem_euclid(64)).unwrap_or(0);
        (index, usize::try_from(digit).unwrap_or(0), power)
    }

    /// Adds `5 * 10^e`, carrying upwards; a carry out of `hi` adds a limb.
    fn add_half(&mut self, e: i32) {
        let (mut i, _, power) = Self::place(e);
        let mut carry = power.wrapping_mul(5);
        loop {
            let value = self.get(i).wrapping_add(carry);
            if value < LIMB {
                self.set(i, value);
                return;
            }
            self.set(i, value - LIMB);
            if i == wrap(self.hi) {
                self.hi = wrap(self.hi + 1);
                self.set(self.hi, 1);
                return;
            }
            carry = 1;
            i = wrap(i + 1);
        }
    }

    /// Rounds at decimal place `e + 1` to nearest, ties to even; digits below stay.
    fn round(&mut self, e: i32) {
        let (index, digit, _) = Self::place(e);
        let digits = nine_digits(self.get(index));
        let at = |d: usize| digits.get(d).copied().unwrap_or(b'0');
        let up = match at(digit) {
            b'0'..=b'4' => false,
            b'5' => {
                let odd = if digit > 0 {
                    at(digit - 1) & 1 == 1
                } else {
                    self.get(index + 1) & 1 == 1
                };
                odd || (digit + 1..9).any(|d| at(d) != b'0') || self.fraction_below(index)
            }
            _ => true,
        };
        if up {
            self.add_half(e);
        }
    }

    /// Whether a limb from `index` down to, but not including, `lo` is non-zero.
    fn fraction_below(&self, index: usize) -> bool {
        let mut i = index;
        while i != self.lo {
            if self.get(i) != 0 {
                return true;
            }
            i = prev(i);
        }
        false
    }
}

/// The nine digits of a limb, zero-padded. A limb above `10^9 - 1` keeps its low nine digits.
fn nine_digits(limb: u32) -> [u8; 9] {
    let mut digits = [b'0'; 9];
    let mut rest = limb;
    for slot in digits.iter_mut().rev() {
        *slot = b'0' + u8::try_from(rest % 10).unwrap_or(0);
        rest /= 10;
    }
    digits
}

/// `x` (finite) with `precision` digits after the point, as LuaJIT's `%.Nf`.
pub(super) fn fixed(x: f64, precision: u8) -> String {
    let bits = x.to_bits();
    let (high, low) = (bits >> 32, bits & 0xFFFF_FFFF);
    let mut ring = Ring {
        limbs: [0; LIMBS],
        hi: 0,
        lo: 0,
    };
    let biased = i32::try_from((high >> 20) & 0x7FF).unwrap_or(0);
    let mantissa_high = u32::try_from(high & 0xF_FFFF).unwrap_or(0);
    let mut e = if biased == 0 { 1 } else { biased };
    ring.set(
        0,
        if biased == 0 {
            mantissa_high
        } else {
            mantissa_high | 0x10_0000
        },
    );
    e -= 1043;
    if low != 0 {
        e -= 32;
        let low = u32::try_from(low).unwrap_or(0);
        ring.set(0, (ring.get(0) << 3) | (low >> 29));
        ring.mul2k(29, low & 0x1FFF_FFFF);
    }
    if e >= 0 {
        ring.mul2k(e.unsigned_abs(), 0);
    } else {
        ring.div2k(e.unsigned_abs());
        if ring.hi > 0 && ring.get(ring.hi) == 0 {
            ring.hi -= 1;
        }
    }
    if usize::from(precision) < (LIMBS - ring.lo) % LIMBS * 9 {
        ring.round(-i32::from(precision) - 1);
    }
    write(&ring, x.is_sign_negative(), usize::from(precision))
}

/// Lays out the ring: sign, integral limbs, then `precision` fraction digits.
fn write(ring: &Ring, negative: bool, precision: usize) -> String {
    let mut out = String::with_capacity((ring.hi + 2) * 9 + precision);
    if negative {
        out.push('-');
    }
    out.push_str(&ring.get(ring.hi).to_string());
    for i in (0..ring.hi).rev() {
        out.extend(nine_digits(ring.get(i)).map(char::from));
    }
    if precision == 0 {
        return out;
    }
    out.push('.');
    let mut fraction = String::with_capacity(precision + 9);
    let mut i = 0;
    while fraction.len() < precision && i != ring.lo {
        i = prev(i);
        fraction.extend(nine_digits(ring.get(i)).map(char::from));
    }
    while fraction.len() < precision {
        fraction.push('0');
    }
    fraction.truncate(precision);
    out.push_str(&fraction);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_matches_c_on_ordinary_values() {
        let rows: &[(f64, u8, &str)] = &[
            (0.0, 2, "0.00"),
            (-0.0, 0, "-0"),
            (1.5, 0, "2"),
            (2.5, 0, "2"),
            (1e21, 1, "1000000000000000000000.0"),
            (123.456, 4, "123.4560"),
            (0.000_05, 4, "0.0001"),
            (9.995, 2, "9.99"),
        ];
        for (x, precision, want) in rows {
            assert_eq!(fixed(*x, *precision), *want, "{x} %.{precision}f");
        }
    }

    #[test]
    fn fixed_ties_round_to_even() {
        assert_eq!(fixed(0.125, 2), "0.12");
        assert_eq!(fixed(0.375, 2), "0.38");
        assert_eq!(fixed(0.5, 0), "0");
    }

    #[test]
    fn fixed_tiny_numbers_print_the_overwritten_limbs() {
        assert_eq!(fixed(f64::from_bits(1), 0), "906459072");
        assert_eq!(fixed(-f64::from_bits(1), 1), "-906459071.9");
        assert_eq!(fixed(f64::MIN_POSITIVE, 0), "906459072");
        assert_eq!(fixed(1e-150, 1), "0.0");
    }

    #[test]
    fn fixed_tiny_number_threshold_matches_the_image() {
        let power = |k: u64| f64::from_bits((1023 - k) << 52);
        let below = |k: u64| f64::from_bits(((1022 - k) << 52) | ((1 << 52) - 1));
        assert_eq!(fixed(power(506), 0), "0");
        assert_eq!(fixed(below(506), 0), "500000000000000000");
        assert_eq!(fixed(1.9 * power(507), 0), "0");
        assert_eq!(
            fixed(1.99 * power(507), 20),
            "500000000000000000.00000000000000000000"
        );
        assert_eq!(fixed(below(509), 4), "437500000000000000.0000");
        assert_eq!(fixed(power(560), 0), "0");
        assert_eq!(fixed(power(570), 0), "625000000");
        assert_eq!(fixed(power(600), 0), "762080414");
    }
}
