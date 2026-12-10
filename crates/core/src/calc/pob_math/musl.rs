//! musl's `log`, `log2` and `pow`, from the ARM optimized-routines code musl ships, so that
//! `math.log`, `math.pow` and `^` give the bits the PoB image's C library gives.
//!
//! Each routine keeps musl's evaluation order step for step: a different order changes the
//! last bit. The build without fused multiply-add is ported, as the image's x86-64 musl is
//! built without it. Tables are kept as bit patterns, since Rust has no hex float literals.

mod log;
mod log2;
mod pow;

pub(crate) use log::log;
pub(crate) use log2::log2;
pub(crate) use pow::pow;

/// The row `i % N` of a table of bit patterns, as doubles.
fn row<const W: usize, const N: usize>(table: &[[u64; W]; N], i: u64) -> [f64; W] {
    usize::try_from(i % u64::try_from(N).unwrap_or(u64::MAX))
        .ok()
        .and_then(|i| table.get(i))
        .map_or([0.0; W], |row| row.map(f64::from_bits))
}

/// The binary exponent `k` packed in the top 12 bits of `tmp`, read as a signed number.
fn exponent(tmp: u64) -> f64 {
    let k = tmp.cast_signed() >> 52;
    i32::try_from(k).map_or(0.0, f64::from)
}

/// `x` with its subnormal bits normalised: the significand scaled by `2^52` and the exponent
/// moved down by 52, below zero.
fn normalised_subnormal(x: f64) -> u64 {
    (x * 4_503_599_627_370_496.0)
        .to_bits()
        .wrapping_sub(52 << 52)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bits(x: f64) -> u64 {
        x.to_bits()
    }

    #[test]
    fn log_matches_musl_where_fdlibm_differs() {
        assert_eq!(bits(log(3.0)), 0x3ff1_93ea_7aad_030b);
        let x = f64::from_bits(0x3fe3_b296_326d_46df);
        assert_eq!(bits(log(x)), 0xbfdf_0e27_62a1_10d1);
    }

    #[test]
    fn log_and_log2_special_inputs() {
        for f in [log, log2] {
            assert_eq!(f(0.0), f64::NEG_INFINITY);
            assert_eq!(f(-0.0), f64::NEG_INFINITY);
            assert_eq!(f(f64::INFINITY), f64::INFINITY);
            assert!(f(-1.0).is_nan() && f(f64::NAN).is_nan() && f(f64::NEG_INFINITY).is_nan());
            assert_eq!(bits(f(1.0)), 0);
        }
        assert_eq!(log2(f64::from_bits(1)), -1074.0);
        assert_eq!(log2(8.0), 3.0);
        assert_eq!(bits(log(f64::from_bits(1))), bits(-744.440_071_921_381_2));
    }

    #[test]
    fn pow_matches_musl_where_fdlibm_differs() {
        assert_eq!(
            bits(pow(f64::from_bits(0x000f_ffff_ffff_ffff), -0.5)),
            0x5fe0_0000_0000_0000
        );
        assert_eq!(bits(pow(f64::MAX, 0.5)), 0x5ff0_0000_0000_0000);
    }

    #[test]
    fn pow_special_cases() {
        let tiny = f64::from_bits(1);
        let rows: &[(f64, f64, f64)] = &[
            (-2.0, 3.0, -8.0),
            (-2.0, 2.0, 4.0),
            (0.0, -1.0, f64::INFINITY),
            (-0.0, -1.0, f64::NEG_INFINITY),
            (-0.0, 3.0, -0.0),
            (1.0, f64::NAN, 1.0),
            (f64::NAN, 0.0, 1.0),
            (-1.0, f64::INFINITY, 1.0),
            (0.5, f64::INFINITY, 0.0),
            (0.5, f64::NEG_INFINITY, f64::INFINITY),
            (2.0, 1024.0, f64::INFINITY),
            (-2.0, 1025.0, f64::NEG_INFINITY),
            (2.0, -1074.0, tiny),
            (2.0, -1075.0, 0.0),
            (tiny, 0.5, f64::from_bits(0x1e60_0000_0000_0000)),
            (2.0, 1e-20, 1.0),
            (10.0, 2.0, 100.0),
        ];
        for (x, y, want) in rows {
            assert_eq!(bits(pow(*x, *y)), bits(*want), "pow({x}, {y})");
        }
        assert!(pow(-8.0, 1.0 / 3.0).is_nan());
        assert!(pow(f64::NAN, 1.0).is_nan());
    }
}
