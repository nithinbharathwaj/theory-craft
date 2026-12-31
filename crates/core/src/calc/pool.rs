//! Pool arithmetic shared by every actor with life, mana and spirit: a pool's maximum from its
//! modifiers, and what a reservation leaves of it (ADR-0001 §4).
//!
//! The block is pure: the caller queries the modifiers in PoB's order and hands them over, so the
//! player and, later, minions run the same arithmetic.

// Behaviour reference: Modules/CalcDefence.lua calcs.doActorLifeManaSpirit,
// calcs.doActorLifeManaSpiritReservation § the per-pool outputs @ 0ed218c5

use super::pob_math::{helpers, lua};
use super::scaler::Scaler;

/// The modifiers of one pool's maximum, each already summed in PoB's order.
///
/// ```
/// use tc_core::calc::pool::PoolMods;
/// use tc_core::calc::scaler::Scaler;
///
/// let life = PoolMods {
///     base: 100.0,
///     extra: 0.0,
///     total: 5.0,
///     converted: 0.0,
///     scaler: Scaler::new(50.0, 1.0),
/// };
/// assert_eq!(life.maximum(1.0), 155.0);
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PoolMods {
    /// The `BASE` sum of the pool's name, such as `Life`.
    pub base: f64,
    /// The `BASE` sum of `Extra<pool>`, added after the conversion.
    pub extra: f64,
    /// The `BASE` sum of `<pool>Total`, added after the scaling.
    pub total: f64,
    /// The `BASE` sum of the percentages converted to energy shield, armour and evasion, before
    /// the cap of 100.
    pub converted: f64,
    /// The pool's increased sum and more product.
    pub scaler: Scaler,
}

impl PoolMods {
    /// The maximum: `(base × (1 − converted / 100) + extra) × (1 + increased / 100) × more +
    /// total`, rounded and at least `minimum`, with `converted` capped at 100.
    ///
    /// PoB writes the scaling inline, multiplied left to right
    /// ([`Scaler::apply_left_to_right`]), which differs from `calcLib`'s order in the last bit.
    #[must_use]
    pub fn maximum(self, minimum: f64) -> f64 {
        let converted = lua::min(self.converted, 100.0);
        let kept = self.base * (1.0 - converted / 100.0) + self.extra;
        let scaled = self.scaler.apply_left_to_right(kept) + self.total;
        lua::max(helpers::round(scaled), minimum)
    }
}

/// `value` when it is above 0, else `default`: how PoB reads a percentage mod that only
/// replaces its default when set, such as `LowLifePercentage`.
#[must_use]
pub fn positive_or(value: f64, default: f64) -> f64 {
    if value > 0.0 { value } else { default }
}

/// What is reserved of one pool, before the pool's maximum is known.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Reservation {
    /// The flat amount reserved.
    pub flat: f64,
    /// The percentage of the maximum reserved, rounded up to a whole amount.
    pub percent: f64,
    /// The percentage of the reservation that cannot be cancelled.
    pub uncancellable: f64,
}

impl Reservation {
    /// The reservation of a pool whose maximum is `maximum`: the flat amount plus
    /// `ceil(maximum × percent / 100)`.
    ///
    /// ```
    /// use tc_core::calc::pool::Reservation;
    ///
    /// let reserved = Reservation { flat: 10.0, percent: 25.0, uncancellable: 0.0 }.of(101.0);
    /// assert_eq!(reserved.reserved(), 36.0);
    /// assert_eq!(reserved.unreserved(), 65.0);
    /// ```
    #[must_use]
    pub fn of(self, maximum: f64) -> ReservedPool {
        ReservedPool {
            maximum,
            reserved: self.flat + lua::ceil(maximum * self.percent / 100.0),
            uncancellable: self.uncancellable,
        }
    }
}

/// One pool with its reservation applied: the reservation outputs PoB writes per pool.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReservedPool {
    maximum: f64,
    reserved: f64,
    uncancellable: f64,
}

/// The reserved and unreserved shares of a pool, in percent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shares {
    /// The reserved share, at most 100.
    pub reserved: f64,
    /// The unreserved share, below 0 when more than the maximum is reserved.
    pub unreserved: f64,
}

impl ReservedPool {
    /// The amount reserved, at most the maximum.
    #[must_use]
    pub fn reserved(self) -> f64 {
        lua::min(self.reserved, self.maximum)
    }

    /// The maximum minus the whole reservation, which may be negative.
    #[must_use]
    pub fn unreserved(self) -> f64 {
        self.maximum - self.reserved
    }

    /// PoB's `UncancellableReservation`: the uncancellable percentage, at most 0.
    #[must_use]
    pub fn uncancellable(self) -> f64 {
        lua::min(self.uncancellable, 0.0)
    }

    /// PoB's `CancellableReservation`: 100 minus the uncancellable percentage.
    #[must_use]
    pub fn cancellable(self) -> f64 {
        100.0 - self.uncancellable
    }

    /// The reserved and unreserved shares, or `None` when the maximum is not above 0, where PoB
    /// writes neither.
    #[must_use]
    pub fn shares(self) -> Option<Shares> {
        (self.maximum > 0.0).then(|| Shares {
            reserved: lua::min(self.reserved / self.maximum * 100.0, 100.0),
            unreserved: (self.maximum - self.reserved) / self.maximum * 100.0,
        })
    }

    /// Whether the unreserved fraction of a maximum above 0 is at most `threshold`, which makes
    /// the pool low.
    #[must_use]
    pub fn is_low(self, threshold: f64) -> bool {
        self.maximum > 0.0 && (self.maximum - self.reserved) / self.maximum <= threshold
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pool(base: f64, converted: f64, scaler: Scaler) -> PoolMods {
        PoolMods {
            base,
            extra: 0.0,
            total: 0.0,
            converted,
            scaler,
        }
    }

    #[test]
    fn maximum_scales_left_to_right_before_rounding() {
        let scaler = Scaler::new(125.0, 1.2);
        assert_eq!(
            pool(5.0, 0.0, scaler).maximum(1.0),
            14.0,
            "(5 × 2.25) × 1.2 is 13.5; 5 × (2.25 × 1.2) is below it and rounds to 13"
        );
    }

    #[test]
    fn maximum_converts_base_before_extra_and_adds_total_after_scaling() {
        let mods = PoolMods {
            base: 100.0,
            extra: 20.0,
            total: 7.0,
            converted: 50.0,
            scaler: Scaler::new(100.0, 1.0),
        };
        assert_eq!(mods.maximum(1.0), 147.0, "(100 × 0.5 + 20) × 2 + 7");
    }

    #[test]
    fn maximum_caps_conversion_at_100_and_floors_the_result_at_the_minimum() {
        let scaler = Scaler::new(0.0, 1.0);
        let converted = PoolMods {
            extra: 10.0,
            ..pool(500.0, 150.0, scaler)
        };
        assert_eq!(
            converted.maximum(1.0),
            10.0,
            "all of the base converted, not 150%"
        );
        assert_eq!(pool(-20.0, 0.0, scaler).maximum(1.0), 1.0);
        assert_eq!(pool(-20.0, 0.0, scaler).maximum(0.0), 0.0);
        assert_eq!(
            pool(0.4, 0.0, scaler).maximum(0.0),
            0.0,
            "spirit may round to 0"
        );
        assert_eq!(pool(2.5, 0.0, scaler).maximum(1.0), 3.0, "ties round up");
    }

    #[test]
    fn positive_or_keeps_only_a_value_above_zero() {
        assert_eq!(positive_or(0.5, 0.35), 0.5);
        assert_eq!(positive_or(0.0, 0.35), 0.35);
        assert_eq!(positive_or(-1.0, 0.35), 0.35);
    }

    #[test]
    fn reservation_rounds_the_percentage_up_and_caps_reserved_at_the_maximum() {
        let reservation = Reservation {
            flat: 30.0,
            percent: 90.0,
            uncancellable: 0.0,
        };
        let pool = reservation.of(101.0);
        assert_eq!(pool.reserved(), 101.0, "30 + ceil(90.9) capped at 101");
        assert_eq!(pool.unreserved(), -20.0);
        let shares = pool.shares().unwrap();
        assert_eq!(shares.reserved, 100.0);
        assert_eq!(shares.unreserved, -20.0 / 101.0 * 100.0);
    }

    #[test]
    fn reservation_without_anything_reserved_leaves_the_whole_pool() {
        let pool = Reservation::default().of(350.0);
        assert_eq!(
            [
                pool.reserved(),
                pool.unreserved(),
                pool.uncancellable(),
                pool.cancellable()
            ],
            [0.0, 350.0, 0.0, 100.0]
        );
        assert_eq!(
            pool.shares(),
            Some(Shares {
                reserved: 0.0,
                unreserved: 100.0
            })
        );
    }

    #[test]
    fn reservation_uncancellable_is_at_most_zero_and_cancellable_is_its_complement() {
        let pool = Reservation {
            uncancellable: 40.0,
            ..Reservation::default()
        }
        .of(10.0);
        assert_eq!([pool.uncancellable(), pool.cancellable()], [0.0, 60.0]);
    }

    #[test]
    fn reserved_pool_of_zero_maximum_has_no_shares_and_is_not_low() {
        let pool = Reservation::default().of(0.0);
        assert_eq!(pool.shares(), None);
        assert!(!pool.is_low(1.0));
    }

    #[test]
    fn reserved_pool_is_low_when_the_unreserved_fraction_reaches_the_threshold() {
        let reservation = Reservation {
            flat: 65.0,
            ..Reservation::default()
        };
        assert!(
            reservation.of(100.0).is_low(0.35),
            "exactly at the threshold"
        );
        assert!(!reservation.of(101.0).is_low(0.35));
    }
}
