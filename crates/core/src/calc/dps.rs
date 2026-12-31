//! Average hit, average damage, burst damage and DPS for one offence pass (design note 0010 §1,
//! stage `offence.average_dps`).

// Behaviour reference: Modules/CalcOffence.lua calcs.offence § calculate average damage and
// final DPS (lines 4800-4817) @ 868135ae

/// The summed averages of a pass's two inner hit passes, PoB's `totalHitAvg` and
/// `totalCritAvg`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HitAverages {
    /// `totalHitAvg`, the non-crit hit.
    pub hit: f64,
    /// `totalCritAvg`, the crit.
    pub crit: f64,
}

impl HitAverages {
    /// `AverageHit` for a pass with crit chance `crit_chance`, in percent.
    #[must_use]
    pub fn average_hit(self, crit_chance: f64) -> f64 {
        self.hit * (1.0 - crit_chance / 100.0) + self.crit * crit_chance / 100.0
    }
}

/// `AverageDamage`: the average hit scaled by the chance to hit, in percent.
#[must_use]
pub fn average_damage(average_hit: f64, hit_chance: f64) -> f64 {
    average_hit * hit_chance / 100.0
}

/// `AverageBurstDamage`: the first hit's damage, then each further hit's scaled by
/// `repeat_penalty`.
#[must_use]
pub fn burst_damage(average_damage: f64, hits: f64, repeat_penalty: f64) -> f64 {
    average_damage + average_damage * (hits - 1.0) * repeat_penalty
}

/// `TotalDPS`: the average damage at `rate` hits per second, scaled by the DPS and quantity
/// multipliers.
#[must_use]
pub fn total_dps(average_damage: f64, rate: f64, dps_multiplier: f64, quantity: f64) -> f64 {
    average_damage * rate * dps_multiplier * quantity
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn average_hit_weights_hit_and_crit_by_crit_chance_bit_for_bit() {
        let averages = HitAverages {
            hit: 1.375,
            crit: 2.75,
        };
        let crit_chance: f64 = 5.0;
        let want = 1.375 * (1.0 - crit_chance / 100.0) + 2.75 * crit_chance / 100.0;
        assert_eq!(averages.average_hit(crit_chance).to_bits(), want.to_bits());
        assert_eq!(averages.average_hit(0.0), 1.375);
        assert_eq!(averages.average_hit(100.0), 2.75);
    }

    #[test]
    fn crit_term_multiplies_before_dividing() {
        let averages = HitAverages {
            hit: 0.0,
            crit: 0.7,
        };
        assert_eq!(
            averages.average_hit(5.0).to_bits(),
            (0.7_f64 * 5.0 / 100.0).to_bits()
        );
        assert_ne!(
            (0.7_f64 * 5.0 / 100.0).to_bits(),
            (0.7_f64 * (5.0 / 100.0)).to_bits()
        );
    }

    #[test]
    fn average_damage_scales_by_hit_chance() {
        assert_eq!(average_damage(10.0, 61.0), 6.1);
        assert_eq!(average_damage(10.0, 100.0), 10.0);
    }

    #[test]
    fn one_hit_bursts_its_average_damage_and_repeats_take_the_penalty() {
        assert_eq!(burst_damage(4.0, 1.0, 0.5), 4.0);
        assert_eq!(burst_damage(4.0, 3.0, 1.0), 12.0);
        assert_eq!(burst_damage(4.0, 3.0, 0.5), 8.0);
    }

    #[test]
    fn total_dps_multiplies_rate_and_multipliers_in_order() {
        assert_eq!(total_dps(2.0, 1.5, 2.0, 1.0), 6.0);
        assert_eq!(total_dps(2.0, 1.5, 2.0, 3.0), 18.0);
    }
}
