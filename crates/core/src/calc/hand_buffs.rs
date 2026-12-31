//! Ruthless blows and the uptime of empowered and ancestrally boosted attacks for one offence pass
//! (design note 0010 §1, stage `offence.hand_buffs`).

// Behaviour reference: Modules/CalcOffence.lua calcs.offence § Ruthless (lines 3819-3839),
// empowered and boosted attack uptime (lines 3870-3955) @ 868135ae

use super::pob_math::{helpers, lua};

/// The config tab's Ruthless support mode, PoB's `configInput.ruthlessSupportMode`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RuthlessMode {
    /// `AVERAGE`, the default.
    Average,
    /// `MAX`.
    Max,
}

impl RuthlessMode {
    /// The mode of the config input, `None` for a value PoB does not recognise.
    #[must_use]
    pub fn from_input(input: Option<&str>) -> Option<Self> {
        match input {
            None | Some("AVERAGE") => Some(Self::Average),
            Some("MAX") => Some(Self::Max),
            Some(_) => None,
        }
    }
}

/// The ruthless blows of one pass.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RuthlessBlows {
    /// The chance a hit is a ruthless blow, in percent.
    pub chance: f64,
    /// In `MAX` mode, the `MORE` `DPS` mod for dealing only ruthless blows.
    pub dps_more: Option<f64>,
}

impl RuthlessBlows {
    /// No ruthless blows.
    pub const NONE: Self = Self {
        chance: 0.0,
        dps_more: None,
    };

    /// The blows of a skill that deals one every `max_count` hits, in `mode`.
    #[must_use]
    pub fn new(max_count: f64, mode: RuthlessMode) -> Self {
        match mode {
            RuthlessMode::Average => Self {
                chance: helpers::round(100.0 / max_count),
                dps_more: None,
            },
            RuthlessMode::Max => Self {
                chance: 100.0,
                dps_more: Some(-100.0 + 100.0 / max_count),
            },
        }
    }

    /// The `MORE` `EnemyHeavyStunBuildup` of the blows with `BASE` `RuthlessBlowStunMultiplier`
    /// `multiplier`.
    #[must_use]
    pub fn stun_buildup_more(&self, multiplier: f64) -> f64 {
        self.chance / 100.0 * (multiplier / 100.0) * 100.0
    }
}

/// Whether an attack uptime is forced to 100%.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Uptime {
    /// The largest of its sources.
    Sources,
    /// Forced by a `Max…UptimeRatio` flag.
    Full,
}

/// An attack uptime ratio in percent: the largest of `earlier` and each source's.
#[must_use]
pub fn uptime_ratio(earlier: Option<f64>, sources: &[Option<f64>], uptime: Uptime) -> f64 {
    match uptime {
        Uptime::Full => 100.0,
        Uptime::Sources => sources
            .iter()
            .fold(earlier.unwrap_or(0.0), |ratio, source| {
                lua::max(ratio, source.unwrap_or(0.0))
            }),
    }
}

/// Whether every hit gets a buff's full effect (`Condition:WarcryMaxHit`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HitCase {
    /// Hits are averaged over the uptime.
    Average,
    /// Every hit gets the full effect.
    Max,
}

/// The `INC` mod a buff adds from `increased` at `uptime` percent.
#[must_use]
pub fn uptime_scaled(increased: f64, uptime: f64, case: HitCase) -> f64 {
    match case {
        HitCase::Max => increased,
        HitCase::Average => increased * uptime / 100.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ruthless_mode_reads_the_config_input_and_defaults_to_average() {
        assert_eq!(RuthlessMode::from_input(None), Some(RuthlessMode::Average));
        assert_eq!(
            RuthlessMode::from_input(Some("AVERAGE")),
            Some(RuthlessMode::Average)
        );
        assert_eq!(
            RuthlessMode::from_input(Some("MAX")),
            Some(RuthlessMode::Max)
        );
        assert_eq!(RuthlessMode::from_input(Some("max")), None);
    }

    #[test]
    fn average_ruthless_blows_round_their_share_of_hits() {
        let blows = RuthlessBlows::new(3.0, RuthlessMode::Average);
        assert_eq!((blows.chance, blows.dps_more), (33.0, None));
        assert_eq!(RuthlessBlows::new(8.0, RuthlessMode::Average).chance, 13.0);
    }

    #[test]
    fn max_ruthless_blows_always_land_and_cut_dps_to_their_share() {
        let blows = RuthlessBlows::new(4.0, RuthlessMode::Max);
        assert_eq!((blows.chance, blows.dps_more), (100.0, Some(-75.0)));
    }

    #[test]
    fn stun_buildup_scales_the_multiplier_by_the_blow_chance() {
        let blows = RuthlessBlows::new(3.0, RuthlessMode::Average);
        let want: f64 = 33.0 / 100.0 * (150.0 / 100.0) * 100.0;
        assert_eq!(blows.stun_buildup_more(150.0).to_bits(), want.to_bits());
        assert_eq!(RuthlessBlows::NONE.stun_buildup_more(150.0), 0.0);
    }

    #[test]
    fn uptime_is_the_largest_source_or_the_earlier_pass_unless_forced() {
        let sources = [None, Some(40.0), Some(25.0)];
        assert_eq!(uptime_ratio(None, &sources, Uptime::Sources), 40.0);
        assert_eq!(uptime_ratio(Some(60.0), &sources, Uptime::Sources), 60.0);
        assert_eq!(uptime_ratio(None, &[None, None], Uptime::Sources), 0.0);
        assert_eq!(uptime_ratio(None, &sources, Uptime::Full), 100.0);
    }

    #[test]
    fn a_buff_is_scaled_by_uptime_unless_every_hit_is_the_max() {
        assert_eq!(uptime_scaled(30.0, 50.0, HitCase::Average), 15.0);
        assert_eq!(uptime_scaled(30.0, 50.0, HitCase::Max), 30.0);
    }
}
