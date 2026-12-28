//! Critical hit chance, damage bonus and their combined effect for one offence pass (design note
//! 0010 §1, stage `offence.crit`).

// Behaviour reference: Modules/CalcOffence.lua calcs.offence § crit chance, crit multiplier and
// their combined effect (lines 3961-4198) @ 868135ae

use super::pob_math::{helpers, lua};

/// The `repeatMode` config of a spell that only crits on its final repeat.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RepeatMode {
    /// `None`: no repeat is the final one.
    None,
    /// `AVERAGE`: the final repeat's crit spread over every repeat.
    Average,
    /// Any other mode: the final repeat.
    Final,
}

impl RepeatMode {
    /// The mode of the config input `repeatMode`, as offence compares it.
    #[must_use]
    pub fn from_input(input: Option<&str>) -> Self {
        match input {
            Some("None") => Self::None,
            Some("AVERAGE") => Self::Average,
            _ => Self::Final,
        }
    }
}

/// The crit chance of a spell that always crits on its final repeat and never otherwise, with
/// `repeats` repeats.
#[must_use]
pub fn final_repeat_chance(repeats: f64, mode: RepeatMode) -> f64 {
    match mode {
        RepeatMode::None => 0.0,
        RepeatMode::Average => 100.0 / repeats,
        RepeatMode::Final => 100.0,
    }
}

/// The mod sums that scale the base crit chance; the enemy's only count in effective mode.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChanceScaling {
    /// `BASE` `CritChance` added to the base.
    pub added: f64,
    /// `INC` `CritChance`, with the enemy's `INC` `SelfCritChance`.
    pub increased: f64,
    /// `More` of `CritChance`.
    pub more: f64,
    /// The enemy's `BASE` `SelfCritChance`, added after scaling.
    pub enemy_added: f64,
}

impl ChanceScaling {
    /// No scaling, as with an overridden crit chance.
    pub const NONE: Self = Self {
        added: 0.0,
        increased: 0.0,
        more: 1.0,
        enemy_added: 0.0,
    };
}

/// The rolls of effective mode.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EffectiveRolls {
    /// The pass's `AccuracyHitChance`: a crit needs a second accuracy check.
    pub accuracy_hit_chance: f64,
    /// `CritChanceLucky`: the chance rolls twice.
    pub lucky: bool,
    /// `BifurcateCrit`: the crit rolls twice.
    pub bifurcate: bool,
    /// With `InevitableCriticalHits`, the damage bonus each re-roll loses, in percent
    /// (`data.inevitableCritDamageBonusPerReroll`).
    pub inevitable: Option<f64>,
}

/// What a rolled crit chance is calculated from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChanceInputs {
    /// The `CritChance` override, if any.
    pub chance_override: Option<f64>,
    /// The base chance: the override, else the hand's or skill's, unless a base override
    /// replaces it.
    pub base: f64,
    /// The scaling, ignored when [`chance_override`](Self::chance_override) is set.
    pub scaling: ChanceScaling,
    /// The crit chance cap.
    pub cap: f64,
    /// The effective-mode rolls, `None` outside effective mode.
    pub effective: Option<EffectiveRolls>,
}

/// A rolled crit chance at each step that PoB writes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Chance {
    /// `PreEffectiveCritChance`: the capped chance before any effective-mode roll.
    pub pre_effective: f64,
    /// `PreBifurcateCritChance`.
    pub pre_bifurcate: f64,
    /// `CritChance`.
    pub chance: f64,
    /// The inevitable crit's damage penalty, when every hit crits through re-rolls.
    pub inevitable: Option<Inevitable>,
}

/// The damage penalty of inevitable crits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Inevitable {
    /// The `MORE` `CritMultiplier` mod the skill gains, in whole percent.
    pub less_multiplier: f64,
    /// `CritBifurcates`, when the crit also bifurcates.
    pub bifurcates: Option<f64>,
}

/// The chance that at least one of two rolls of `chance` percent succeeds, in percent.
fn twice(chance: f64) -> f64 {
    (1.0 - lua::pow(1.0 - chance / 100.0, 2.0)) * 100.0
}

/// The rolled crit chance of `inputs`.
#[must_use]
pub fn chance(inputs: &ChanceInputs) -> Chance {
    if inputs.chance_override == Some(100.0) {
        return Chance {
            pre_effective: 100.0,
            pre_bifurcate: 100.0,
            chance: 100.0,
            inevitable: None,
        };
    }
    let scaling = match inputs.chance_override {
        Some(_) => ChanceScaling::NONE,
        None => inputs.scaling,
    };
    let base = inputs.base + scaling.added;
    // The game rolls an integer permyriad chance.
    let raw =
        (base * (1.0 + scaling.increased / 100.0) * scaling.more + scaling.enemy_added) * 100.0;
    let mut chance = lua::min(helpers::round(raw) / 100.0, inputs.cap);
    if base > 0.0 {
        chance = lua::max(chance, 0.0);
    }
    let pre_effective = chance;
    let Some(rolls) = inputs.effective else {
        return Chance {
            pre_effective,
            pre_bifurcate: chance,
            chance,
            inevitable: None,
        };
    };
    chance = chance * rolls.accuracy_hit_chance / 100.0;
    if rolls.lucky {
        chance = twice(chance);
    }
    let pre_bifurcate = chance;
    if rolls.bifurcate {
        chance = twice(chance);
    }
    let inevitable = match rolls.inevitable {
        Some(per_reroll) if chance > 0.0 => Some(inevitable(
            per_reroll,
            pre_bifurcate,
            chance,
            rolls.bifurcate,
        )),
        _ => None,
    };
    Chance {
        pre_effective,
        pre_bifurcate,
        chance: if inevitable.is_some() { 100.0 } else { chance },
        inevitable,
    }
}

/// Inevitable crits re-roll until they crit, each re-roll losing `per_reroll` percent of the
/// damage bonus, additively, until none is left.
fn inevitable(per_reroll: f64, pre_bifurcate: f64, chance: f64, bifurcate: bool) -> Inevitable {
    let crit = chance / 100.0;
    let non_crit = 1.0 - crit;
    let mut bonus_multiplier = 0.0;
    for rerolls in 0..100_u8 {
        let rerolls = f64::from(rerolls);
        let bonus = 1.0 + per_reroll / 100.0 * rerolls;
        if bonus <= 0.0 {
            break;
        }
        bonus_multiplier += bonus * lua::pow(non_crit, rerolls) * crit;
    }
    let bifurcates = bifurcate.then(|| {
        bonus_multiplier = bonus_multiplier * 2.0 * pre_bifurcate / chance;
        lua::pow(pre_bifurcate, 2.0) / chance
    });
    Inevitable {
        less_multiplier: helpers::round_to((1.0 - bonus_multiplier) * -100.0, 0.0),
        bifurcates,
    }
}

/// The skill's own crit damage bonus.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MultiplierScaling {
    /// `NoCritMultiplier`: crits deal no extra damage.
    NoBonus,
    /// The `CritMultiplier` mod sums.
    Scaled {
        /// `BASE` `CritMultiplier`, the extra damage in percent.
        added: f64,
        /// `INC` `CritMultiplier`.
        increased: f64,
        /// `More` of `CritMultiplier`.
        more: f64,
        /// The `CritMultiplier` override, in percent, if any.
        bonus_override: Option<f64>,
    },
}

/// The enemy's `SelfCritMultiplier` sums, which count in effective mode.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EnemyMultiplier {
    /// `BASE` `SelfCritMultiplier`, in percent.
    pub added: f64,
    /// `INC` `SelfCritMultiplier`.
    pub increased: f64,
}

/// What a crit multiplier is calculated from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MultiplierInputs {
    /// The skill's damage bonus.
    pub scaling: MultiplierScaling,
    /// The enemy's sums, `None` outside effective mode.
    pub enemy: Option<EnemyMultiplier>,
    /// The `PreBifurcateCritChance` when a crit that is not inevitable bifurcates in effective
    /// mode.
    pub bifurcation: Option<f64>,
    /// The pass's `CritChance`.
    pub chance: f64,
}

/// A crit multiplier at each step that PoB writes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Multiplier {
    /// `PreEffectiveCritMultiplier`, unless crits deal no extra damage.
    pub pre_effective: Option<f64>,
    /// `CritMultiplier`.
    pub multiplier: f64,
    /// `CritBifurcates` and the `MORE` `CritMultiplier` mod the skill gains, in percent, when
    /// the crit bifurcates.
    pub bifurcation: Option<Bifurcation>,
}

/// The extra damage of a bifurcated crit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bifurcation {
    /// `CritBifurcates`: one plus the chance that a crit crits twice.
    pub bifurcates: f64,
    /// The `MORE` `CritMultiplier` mod the skill gains, floored to two places.
    pub more_multiplier: f64,
}

/// The crit multiplier of `inputs`.
#[must_use]
pub fn multiplier(inputs: &MultiplierInputs) -> Multiplier {
    let MultiplierScaling::Scaled {
        added,
        increased,
        more,
        bonus_override,
    } = inputs.scaling
    else {
        return Multiplier {
            pre_effective: None,
            multiplier: 1.0,
            bifurcation: None,
        };
    };
    let mut extra = match bonus_override {
        Some(bonus) => bonus / 100.0,
        None => added / 100.0 * (1.0 + increased / 100.0) * more,
    };
    let pre_effective = 1.0 + extra;
    let bifurcation = inputs.bifurcation.map(|pre_bifurcate| {
        let both = lua::pow(pre_bifurcate, 2.0) / 100.0;
        let conditional = if inputs.chance > 0.0 {
            both / inputs.chance
        } else {
            0.0
        };
        extra += conditional * extra;
        Bifurcation {
            bifurcates: 1.0 + conditional,
            more_multiplier: helpers::floor_to(conditional * 100.0, 2.0),
        }
    });
    if let Some(enemy) = inputs.enemy {
        let increased = 1.0 + enemy.increased / 100.0;
        extra += enemy.added / 100.0;
        extra = helpers::round_to(extra * increased, 2.0);
    }
    Multiplier {
        pre_effective: Some(pre_effective),
        multiplier: 1.0 + lua::max(0.0, extra),
        bifurcation,
    }
}

/// `CritEffect`: the damage multiplier of `chance` percent crits with `multiplier`.
#[must_use]
pub fn effect(chance: f64, multiplier: f64) -> f64 {
    let chance = chance / 100.0;
    1.0 - chance + chance * multiplier
}

/// `BonusCritDotMultiplier`: the part of `added` `BASE` `CritMultiplier` above 50 that applies
/// to damage over time, `applies` percent of it.
#[must_use]
pub fn bonus_dot_multiplier(added: f64, applies: f64) -> f64 {
    (added - 50.0) * applies / 10000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE_BONUS: MultiplierScaling = MultiplierScaling::Scaled {
        added: 100.0,
        increased: 0.0,
        more: 1.0,
        bonus_override: None,
    };

    fn rolled(base: f64, scaling: ChanceScaling, effective: Option<EffectiveRolls>) -> Chance {
        chance(&ChanceInputs {
            chance_override: None,
            base,
            scaling,
            cap: 100.0,
            effective,
        })
    }

    const fn rolls(accuracy_hit_chance: f64) -> EffectiveRolls {
        EffectiveRolls {
            accuracy_hit_chance,
            lucky: false,
            bifurcate: false,
            inevitable: None,
        }
    }

    fn bits(value: f64) -> u64 {
        value.to_bits()
    }

    #[test]
    fn from_input_matches_only_none_and_average_and_defaults_to_final() {
        let cases = [
            (Some("None"), RepeatMode::None),
            (Some("AVERAGE"), RepeatMode::Average),
            (Some("NONE"), RepeatMode::Final),
            (Some("FINAL_DPS"), RepeatMode::Final),
            (None, RepeatMode::Final),
        ];
        for (input, want) in cases {
            assert_eq!(RepeatMode::from_input(input), want, "{input:?}");
        }
    }

    #[test]
    fn final_repeat_chance_follows_the_repeat_mode() {
        assert_eq!(final_repeat_chance(4.0, RepeatMode::None), 0.0);
        assert_eq!(final_repeat_chance(4.0, RepeatMode::Average), 25.0);
        assert_eq!(final_repeat_chance(4.0, RepeatMode::Final), 100.0);
    }

    #[test]
    fn chance_rounds_to_a_whole_permyriad_after_scaling() {
        let scaling = ChanceScaling {
            added: 1.0,
            increased: 33.0,
            more: 1.1,
            enemy_added: 0.0,
        };
        // (5 + 1) × 1.33 × 1.1 = 8.778…, rounded to 8.78.
        let got = rolled(5.0, scaling, None);
        assert_eq!(bits(got.pre_effective), bits(8.78));
        assert_eq!(bits(got.chance), bits(8.78));
        assert_eq!(bits(got.pre_bifurcate), bits(8.78));
    }

    #[test]
    fn enemy_crit_chance_adds_after_scaling_and_before_rounding() {
        let scaling = ChanceScaling {
            added: 0.0,
            increased: 100.0,
            more: 1.0,
            enemy_added: 10.0,
        };
        assert_eq!(rolled(5.0, scaling, None).chance, 20.0);
    }

    #[test]
    fn chance_is_capped_and_floored_at_zero_only_with_a_positive_base() {
        let negative = ChanceScaling {
            more: -1.0,
            ..ChanceScaling::NONE
        };
        assert_eq!(rolled(5.0, negative, None).chance, 0.0);
        let below_zero_base = ChanceScaling {
            added: -10.0,
            ..ChanceScaling::NONE
        };
        assert_eq!(rolled(5.0, below_zero_base, None).chance, -5.0);
        let over = ChanceScaling {
            increased: 1000.0,
            ..ChanceScaling::NONE
        };
        let capped = chance(&ChanceInputs {
            chance_override: None,
            base: 50.0,
            scaling: over,
            cap: 75.0,
            effective: None,
        });
        assert_eq!(capped.chance, 75.0);
    }

    #[test]
    fn an_override_ignores_scaling_and_a_full_override_skips_every_roll() {
        let scaling = ChanceScaling {
            added: 10.0,
            increased: 100.0,
            more: 2.0,
            enemy_added: 5.0,
        };
        let inputs = ChanceInputs {
            chance_override: Some(30.0),
            base: 30.0,
            scaling,
            cap: 100.0,
            effective: Some(rolls(50.0)),
        };
        let got = chance(&inputs);
        assert_eq!((got.pre_effective, got.chance), (30.0, 15.0));
        let full = chance(&ChanceInputs {
            chance_override: Some(100.0),
            ..inputs
        });
        assert_eq!(
            full,
            Chance {
                pre_effective: 100.0,
                pre_bifurcate: 100.0,
                chance: 100.0,
                inevitable: None,
            }
        );
    }

    #[test]
    fn port_heavy_bow_crit_chance_golden_confirms_crits_with_the_hit_chance() {
        // port-attacks-heavy-bow-crit-chance-ranger-l50: a 5% bow at 65% chance to hit.
        let got = rolled(5.0, ChanceScaling::NONE, Some(rolls(65.0)));
        assert_eq!(bits(got.pre_effective), bits(5.0));
        assert_eq!(bits(got.pre_bifurcate), bits(3.25));
        assert_eq!(bits(got.chance), bits(3.25));
        assert_eq!(bits(effect(got.chance, 2.0)), bits(1.0325));
    }

    #[test]
    fn port_integrated_efficiency_golden_confirms_crits_bit_for_bit() {
        // port-attacks-integrated-efficiency-crit-chance-mercenary-l50: 19.9% at 63% to hit.
        let inputs = ChanceInputs {
            chance_override: Some(19.9),
            base: 19.9,
            scaling: ChanceScaling::NONE,
            cap: 100.0,
            effective: Some(rolls(63.0)),
        };
        let got = chance(&inputs);
        assert_eq!(bits(got.pre_effective), bits(19.9));
        assert_eq!(bits(got.chance), bits(12.536_999_999_999_999));
        assert_eq!(bits(effect(got.chance, 2.0)), bits(1.125_37));
    }

    #[test]
    fn lucky_rolls_twice_before_bifurcation() {
        let lucky = EffectiveRolls {
            lucky: true,
            ..rolls(100.0)
        };
        let got = rolled(10.0, ChanceScaling::NONE, Some(lucky));
        assert_eq!(bits(got.pre_bifurcate), bits(twice(10.0)));
        assert_eq!(bits(got.chance), bits(got.pre_bifurcate));
        let both = EffectiveRolls {
            bifurcate: true,
            ..lucky
        };
        let got = rolled(10.0, ChanceScaling::NONE, Some(both));
        assert_eq!(bits(got.chance), bits(twice(twice(10.0))));
    }

    #[test]
    fn effective_rolls_do_not_apply_outside_effective_mode() {
        let got = rolled(10.0, ChanceScaling::NONE, None);
        assert_eq!((got.pre_bifurcate, got.chance), (10.0, 10.0));
    }

    #[test]
    fn port_inevitable_crit_golden_loses_half_the_bonus_per_reroll() {
        // port-attacks-inevitable-crit-ranger-l50: 10% chance, 100% bonus.
        let inevitable = EffectiveRolls {
            inevitable: Some(-50.0),
            ..rolls(100.0)
        };
        let got = rolled(10.0, ChanceScaling::NONE, Some(inevitable));
        assert_eq!(
            (got.pre_effective, got.pre_bifurcate, got.chance),
            (10.0, 10.0, 100.0)
        );
        let penalty = got.inevitable.unwrap();
        assert_eq!(penalty.less_multiplier, -85.0);
        assert_eq!(penalty.bifurcates, None);
        let more = 1.0 + penalty.less_multiplier / 100.0;
        let bonus = MultiplierScaling::Scaled {
            added: 100.0,
            increased: 0.0,
            more,
            bonus_override: None,
        };
        let got = multiplier(&MultiplierInputs {
            scaling: bonus,
            enemy: Some(EnemyMultiplier {
                added: 0.0,
                increased: 0.0,
            }),
            bifurcation: None,
            chance: got.chance,
        });
        assert_eq!(bits(got.multiplier), bits(1.15));
        assert_eq!(got.pre_effective.map(bits), Some(bits(1.15)));
        assert_eq!(bits(effect(100.0, got.multiplier)), bits(1.15));
    }

    #[test]
    fn port_inevitable_bifurcated_golden_scales_the_bonus_by_the_crits_per_stage() {
        // port-attacks-inevitable-crit-bifurcated-ranger-l50.
        let both = EffectiveRolls {
            bifurcate: true,
            inevitable: Some(-50.0),
            ..rolls(100.0)
        };
        let got = rolled(10.0, ChanceScaling::NONE, Some(both));
        assert_eq!((got.pre_bifurcate, got.chance), (10.0, 100.0));
        let penalty = got.inevitable.unwrap();
        assert_eq!(penalty.less_multiplier, -72.0);
        assert_eq!(
            penalty.bifurcates.map(bits),
            Some(bits(5.263_157_894_736_844))
        );
    }

    #[test]
    fn port_inevitable_zero_chance_golden_never_crits() {
        // port-attacks-inevitable-crit-zero-chance-ranger-l50.
        let inevitable = EffectiveRolls {
            inevitable: Some(-50.0),
            ..rolls(100.0)
        };
        let got = rolled(0.0, ChanceScaling::NONE, Some(inevitable));
        assert_eq!((got.chance, got.inevitable), (0.0, None));
    }

    #[test]
    fn the_inevitable_bonus_stops_when_no_bonus_is_left_or_after_100_rolls() {
        let tiny = EffectiveRolls {
            inevitable: Some(-1.0),
            ..rolls(100.0)
        };
        let got = rolled(0.01, ChanceScaling::NONE, Some(tiny))
            .inevitable
            .unwrap();
        let crit = 0.01 / 100.0;
        let mut sum = 0.0;
        for rerolls in 0..100_u8 {
            let rerolls = f64::from(rerolls);
            sum += (1.0 - 0.01 * rerolls) * lua::pow(1.0 - crit, rerolls) * crit;
        }
        assert_eq!(
            got.less_multiplier,
            helpers::round_to((1.0 - sum) * -100.0, 0.0)
        );
        assert_eq!(got.less_multiplier, -99.0);
    }

    #[test]
    fn port_crit_damage_golden_scales_the_base_bonus() {
        // port-attacks-heavy-bow-crit-damage-ranger-l50: 25% increased crit damage bonus.
        let bonus = MultiplierScaling::Scaled {
            added: 100.0,
            increased: 25.0,
            more: 1.0,
            bonus_override: None,
        };
        let got = multiplier(&MultiplierInputs {
            scaling: bonus,
            enemy: Some(EnemyMultiplier {
                added: 0.0,
                increased: 0.0,
            }),
            bifurcation: None,
            chance: 3.25,
        });
        assert_eq!(got.pre_effective, Some(2.25));
        assert_eq!(got.multiplier, 2.25);
        assert_eq!(bits(effect(3.25, got.multiplier)), bits(1.040_625));
    }

    #[test]
    fn port_garukhan_golden_bifurcates_an_overridden_bonus() {
        // port-attacks-garukhan-bifurcated-monk-l50: 50% chance, a 1000000% bonus override.
        let crit = rolled(
            0.0,
            ChanceScaling {
                added: 50.0,
                ..ChanceScaling::NONE
            },
            Some(EffectiveRolls {
                bifurcate: true,
                ..rolls(100.0)
            }),
        );
        assert_eq!((crit.pre_bifurcate, crit.chance), (50.0, 75.0));
        let got = multiplier(&MultiplierInputs {
            scaling: MultiplierScaling::Scaled {
                added: 100.0,
                increased: 0.0,
                more: 1.0,
                bonus_override: Some(1_000_000.0),
            },
            enemy: Some(EnemyMultiplier {
                added: 0.0,
                increased: 0.0,
            }),
            bifurcation: Some(crit.pre_bifurcate),
            chance: crit.chance,
        });
        assert_eq!(got.pre_effective, Some(10001.0));
        assert_eq!(bits(got.multiplier), bits(13334.33));
        let bifurcation = got.bifurcation.unwrap();
        assert_eq!(bits(bifurcation.bifurcates), bits(1.333_333_333_333_333_3));
        assert_eq!(bits(bifurcation.more_multiplier), bits(33.33));
        assert_eq!(
            bits(effect(crit.chance, got.multiplier)),
            bits(10_000.997_5)
        );
    }

    #[test]
    fn bifurcation_with_no_crit_chance_adds_nothing() {
        let got = multiplier(&MultiplierInputs {
            scaling: BASE_BONUS,
            enemy: None,
            bifurcation: Some(0.0),
            chance: 0.0,
        });
        assert_eq!(got.multiplier, 2.0);
        assert_eq!(
            got.bifurcation,
            Some(Bifurcation {
                bifurcates: 1.0,
                more_multiplier: 0.0,
            })
        );
    }

    #[test]
    fn the_enemy_bonus_adds_then_scales_and_rounds_to_two_places() {
        let got = multiplier(&MultiplierInputs {
            scaling: BASE_BONUS,
            enemy: Some(EnemyMultiplier {
                added: 10.0,
                increased: 33.0,
            }),
            bifurcation: None,
            chance: 50.0,
        });
        // (1 + 0.1) × 1.33 = 1.463, rounded to 1.46.
        assert_eq!(got.pre_effective, Some(2.0));
        assert_eq!(bits(got.multiplier), bits(2.46));
        let unrounded = multiplier(&MultiplierInputs {
            enemy: None,
            scaling: MultiplierScaling::Scaled {
                added: 100.0,
                increased: 0.0,
                more: 1.463,
                bonus_override: None,
            },
            bifurcation: None,
            chance: 50.0,
        });
        assert_eq!(bits(unrounded.multiplier), bits(2.463));
    }

    #[test]
    fn the_multiplier_is_at_least_one_and_exactly_one_without_a_bonus() {
        let negative = MultiplierScaling::Scaled {
            added: -50.0,
            increased: 0.0,
            more: 1.0,
            bonus_override: None,
        };
        let got = multiplier(&MultiplierInputs {
            scaling: negative,
            enemy: None,
            bifurcation: None,
            chance: 10.0,
        });
        assert_eq!((got.pre_effective, got.multiplier), (Some(0.5), 1.0));
        let none = multiplier(&MultiplierInputs {
            scaling: MultiplierScaling::NoBonus,
            enemy: None,
            bifurcation: Some(10.0),
            chance: 10.0,
        });
        assert_eq!(
            none,
            Multiplier {
                pre_effective: None,
                multiplier: 1.0,
                bifurcation: None,
            }
        );
    }

    #[test]
    fn port_local_crit_spell_golden_effect_is_bit_for_bit() {
        // port-attacks-local-crit-spell-base-monk-l50: 7% with a 100% bonus.
        assert_eq!(bits(effect(7.0, 2.0)), bits(1.069_999_999_999_999_8));
    }

    #[test]
    fn the_dot_bonus_counts_the_base_bonus_above_fifty() {
        assert_eq!(bonus_dot_multiplier(100.0, 0.0), 0.0);
        assert_eq!(bonus_dot_multiplier(150.0, 50.0), 0.5);
    }
}
