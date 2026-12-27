//! What one skill reserves of life, mana and spirit, from its bases and its reservation
//! modifiers (ADR-0001 §4, design note 0023 §3).
//!
//! The block is pure: the caller reads the bases from the skill's data and queries the
//! modifiers in PoB's order; the totals feed [`Reservation`](super::pool::Reservation).

// Behaviour reference: Modules/CalcDefence.lua calcs.doActorLifeManaSpiritReservation
// (lines 216-296) @ 868135ae

use super::pob_math::{helpers, lua};

/// A pool a skill can reserve, in PoB's order of the per-pool outputs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pool {
    /// Life.
    Life,
    /// Mana.
    Mana,
    /// Spirit.
    Spirit,
}

impl Pool {
    /// Every pool, in PoB's order.
    pub const ALL: [Self; 3] = [Self::Life, Self::Mana, Self::Spirit];
}

/// One value per pool.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PerPool<T> {
    /// Life's value.
    pub life: T,
    /// Mana's value.
    pub mana: T,
    /// Spirit's value.
    pub spirit: T,
}

impl<T> PerPool<T> {
    /// The value of `pool`.
    #[must_use]
    pub fn get(&self, pool: Pool) -> &T {
        match pool {
            Pool::Life => &self.life,
            Pool::Mana => &self.mana,
            Pool::Spirit => &self.spirit,
        }
    }

    /// The value of `pool`, to change it.
    pub fn get_mut(&mut self, pool: Pool) -> &mut T {
        match pool {
            Pool::Life => &mut self.life,
            Pool::Mana => &mut self.mana,
            Pool::Spirit => &mut self.spirit,
        }
    }
}

/// A flat amount and a percentage of a pool.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Amounts {
    /// The flat amount.
    pub flat: f64,
    /// The percentage of the pool's maximum.
    pub percent: f64,
}

/// The values that replace a pool's computed reservation, PoB's
/// `<Pool>ReservationFlatForced` and `<Pool>ReservationPercentForced`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Forced {
    /// The flat amount reserved whatever the modifiers.
    pub flat: Option<f64>,
    /// The percentage reserved whatever the modifiers.
    pub percent: Option<f64>,
}

/// One skill's bases per pool, before its modifiers, with their forced replacements.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SkillBases {
    /// The base amounts.
    pub base: PerPool<Amounts>,
    /// The forced values.
    pub forced: PerPool<Forced>,
}

impl SkillBases {
    /// `BloodMagicReserved`: mana's bases move onto life's, and mana's forced values replace
    /// life's. Returns whether mana had a forced value: PoB moves it out of the skill's data, so
    /// its next evaluation of the same skill finds none and reserves life from the bases.
    #[must_use]
    pub fn reserve_life_instead_of_mana(&mut self) -> bool {
        let mana = std::mem::take(&mut self.base.mana);
        self.base.life.flat += mana.flat;
        self.base.life.percent += mana.percent;
        let forced = std::mem::take(&mut self.forced.mana);
        self.forced.life = forced;
        forced.flat.is_some() || forced.percent.is_some()
    }

    /// `LifeReservePercentPerSpirit` at `rate`: when `rate` is above 0, spirit's flat base and
    /// then its percentage, each times `rate`, are added to life's percentage, and spirit's
    /// bases become 0.
    pub fn reserve_life_per_spirit(&mut self, rate: f64) {
        if rate > 0.0 {
            let spirit = std::mem::take(&mut self.base.spirit);
            self.base.life.percent += spirit.flat * rate;
            self.base.life.percent += spirit.percent * rate;
        }
    }
}

/// PoB's reservation multiplier: the `ReservationMultiplier` more product `more`, floored to
/// four places.
///
/// ```
/// use tc_core::calc::reservation::multiplier;
///
/// assert_eq!(multiplier(1.2 * 0.9), 1.08);
/// assert_eq!(multiplier(1.123_456), 1.1234);
/// ```
#[must_use]
pub fn multiplier(more: f64) -> f64 {
    helpers::floor_to(more, 4.0)
}

/// One pool's reservation modifiers for one skill, each folded in PoB's order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReservationMods {
    /// The more product of `<pool>Reserved` and `Reserved`.
    pub more: f64,
    /// The increased sum of `<pool>Reserved` and `Reserved`.
    pub increased: f64,
    /// The increased sum of `<pool>ReservationEfficiency` and `ReservationEfficiency`, before
    /// its floor of −100.
    pub efficiency: f64,
    /// The more product of the same efficiency names.
    pub efficiency_more: f64,
}

impl ReservationMods {
    /// What the skill reserves of a pool with bases `base`, at reservation multiplier
    /// `multiplier`: each forced value as it is, else the base scaled by the modifiers,
    /// the flat amount rounded to a whole number and the percentage to two places, at least 0.
    ///
    /// The scaling is `base × multiplier × (100 + increased) / 100 × more / (1 + efficiency /
    /// 100) / efficiency_more`, evaluated left to right as PoB writes it, and 0 when `more` is
    /// not above 0, `increased` not above −100 or the multiplied base is 0.
    ///
    /// ```
    /// use tc_core::calc::reservation::{Amounts, Forced, ReservationMods};
    ///
    /// let mods = ReservationMods { more: 1.0, increased: 0.0, efficiency: 20.0, efficiency_more: 1.0 };
    /// let base = Amounts { flat: 30.0, percent: 0.0 };
    /// assert_eq!(mods.reserve(base, 1.0, Forced::default()), Amounts { flat: 25.0, percent: 0.0 });
    /// ```
    #[must_use]
    pub fn reserve(self, base: Amounts, multiplier: f64, forced: Forced) -> Amounts {
        Amounts {
            flat: forced
                .flat
                .unwrap_or_else(|| self.scale(base.flat * multiplier, 0.0)),
            percent: forced
                .percent
                .unwrap_or_else(|| self.scale(base.percent * multiplier, 2.0)),
        }
    }

    fn scale(self, base: f64, places: f64) -> f64 {
        if !(self.more > 0.0 && self.increased > -100.0 && base != 0.0) {
            return 0.0;
        }
        let efficiency = lua::max(self.efficiency, -100.0);
        let scaled = base * (100.0 + self.increased) / 100.0 * self.more
            / (1.0 + efficiency / 100.0)
            / self.efficiency_more;
        lua::max(helpers::round_to(scaled, places), 0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: ReservationMods = ReservationMods {
        more: 1.0,
        increased: 0.0,
        efficiency: 0.0,
        efficiency_more: 1.0,
    };

    fn amounts(flat: f64, percent: f64) -> Amounts {
        Amounts { flat, percent }
    }

    #[test]
    fn reserve_rounds_flat_to_whole_and_percent_to_two_places() {
        let mods = ReservationMods {
            efficiency: 30.0,
            ..PLAIN
        };
        assert_eq!(
            mods.reserve(amounts(30.0, 25.0), 1.0, Forced::default()),
            amounts(23.0, 19.23),
            "30 / 1.3 is 23.08; 25 / 1.3 is 19.2307…"
        );
    }

    #[test]
    fn reserve_evaluates_left_to_right_with_the_multiplier_first() {
        let mods = ReservationMods {
            more: 1.1,
            increased: 10.0,
            efficiency: 10.0,
            efficiency_more: 1.2,
        };
        let percent = 7.0 * 1.08 * (100.0 + 10.0) / 100.0 * 1.1 / (1.0 + 10.0 / 100.0) / 1.2;
        let reserved = mods.reserve(amounts(0.0, 7.0), 1.08, Forced::default());
        assert_eq!(reserved.percent, helpers::round_to(percent, 2.0));
        assert_eq!(reserved.percent, 6.93);
    }

    #[test]
    fn reserve_is_zero_unless_more_increased_and_base_allow_it() {
        let base = amounts(30.0, 10.0);
        let cases = [
            ("more of 0", ReservationMods { more: 0.0, ..PLAIN }, 1.0),
            (
                "increased of -100",
                ReservationMods {
                    increased: -100.0,
                    ..PLAIN
                },
                1.0,
            ),
            ("multiplier of 0", PLAIN, 0.0),
        ];
        for (name, mods, multiplier) in cases {
            let reserved = mods.reserve(base, multiplier, Forced::default());
            assert_eq!(reserved, Amounts::default(), "{name}");
        }
        let barely = ReservationMods {
            increased: -99.0,
            ..PLAIN
        };
        assert_eq!(
            barely.reserve(base, 1.0, Forced::default()),
            amounts(0.0, 0.1),
            "30 × 1% rounds to 0; 10 × 1% is 0.1"
        );
    }

    #[test]
    fn reserve_floors_efficiency_at_minus_100_and_the_result_at_0() {
        let unbounded = ReservationMods {
            efficiency: -250.0,
            ..PLAIN
        };
        let reserved = unbounded.reserve(amounts(30.0, 0.0), 1.0, Forced::default());
        assert_eq!(reserved.flat, f64::INFINITY, "1 + -100/100 is 0");
        let negative = PLAIN.reserve(amounts(-30.0, -1.0), 1.0, Forced::default());
        assert_eq!(negative, Amounts::default());
    }

    #[test]
    fn reserve_takes_forced_values_as_they_are() {
        let forced = Forced {
            flat: Some(7.5),
            percent: Some(45.0),
        };
        let none = ReservationMods { more: 0.0, ..PLAIN };
        assert_eq!(
            none.reserve(amounts(30.0, 10.0), 1.0, forced),
            amounts(7.5, 45.0)
        );
    }

    #[test]
    fn reserve_life_instead_of_mana_moves_bases_and_reports_a_forced_mana_value() {
        let mut bases = SkillBases::default();
        bases.base.life = amounts(5.0, 1.0);
        bases.base.mana = amounts(20.0, 10.0);
        bases.forced.life.flat = Some(3.0);
        bases.forced.mana.percent = Some(45.0);
        assert!(
            bases.reserve_life_instead_of_mana(),
            "a forced mana value is the case PoB evaluates differently the second time"
        );
        assert_eq!(bases.base.life, amounts(25.0, 11.0));
        assert_eq!(bases.base.mana, Amounts::default());
        assert_eq!(bases.forced.mana, Forced::default());
    }

    #[test]
    fn reserve_life_instead_of_mana_without_forced_mana_clears_forced_life() {
        let mut bases = SkillBases::default();
        bases.base.mana = amounts(20.0, 0.0);
        bases.forced.life.flat = Some(3.0);
        assert!(!bases.reserve_life_instead_of_mana());
        assert_eq!(bases.base.life, amounts(20.0, 0.0));
        assert_eq!(bases.forced.life, Forced::default());
    }

    #[test]
    fn reserve_life_per_spirit_scales_spirit_onto_life_percent_only_above_zero() {
        let mut bases = SkillBases::default();
        bases.base.spirit = amounts(30.0, 2.0);
        bases.base.life = amounts(4.0, 1.0);
        let kept = bases;
        bases.reserve_life_per_spirit(0.0);
        assert_eq!(bases, kept);
        bases.reserve_life_per_spirit(0.66);
        assert_eq!(
            bases.base.life,
            amounts(4.0, 1.0 + 30.0 * 0.66 + 2.0 * 0.66)
        );
        assert_eq!(bases.base.spirit, Amounts::default());
    }

    #[test]
    fn multiplier_floors_to_four_places_with_pob_slack() {
        assert_eq!(multiplier(1.0), 1.0);
        assert_eq!(multiplier(0.29), 0.29, "0.29 × 10^4 is 2899.9999…");
        assert_eq!(multiplier(1.123_49), 1.1234);
    }

    #[test]
    fn per_pool_reads_and_writes_each_pool() {
        let mut values = PerPool::<f64>::default();
        for (pool, value) in Pool::ALL.into_iter().zip([1.0, 2.0, 3.0]) {
            *values.get_mut(pool) = value;
        }
        assert_eq!(
            values,
            PerPool {
                life: 1.0,
                mana: 2.0,
                spirit: 3.0
            }
        );
        assert_eq!(Pool::ALL.map(|pool| *values.get(pool)), [1.0, 2.0, 3.0]);
    }
}
