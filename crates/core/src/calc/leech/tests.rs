use super::*;

fn bits(value: f64) -> u64 {
    value.to_bits()
}

const fn range(min: f64, max: f64) -> LeechRange {
    LeechRange {
        average: 0.0,
        min,
        max,
    }
}

#[test]
fn resources_follow_pob_base_resource_list_order() {
    let names = Resource::ALL.map(Resource::pob_name);
    assert_eq!(names, ["Life", "Mana", "EnergyShield"]);
}

#[test]
fn leechable_keeps_the_type_share_of_the_total_with_the_others_at_their_average() {
    let hit = TypeHit {
        min: 10.0,
        max: 30.0,
        average: 20.0,
    };
    let total: f64 = 50.0;
    let got = LeechRange::leechable(40_000.0, total, hit).unwrap();
    let (assumed_min, assumed_max) = (total - (20.0 - 10.0), total + (30.0 - 20.0));
    assert_eq!(bits(got.average), bits(total * (20.0 / total)));
    assert_eq!(bits(got.min), bits(assumed_min * (10.0 / assumed_min)));
    assert_eq!(bits(got.max), bits(assumed_max * (30.0 / assumed_max)));
}

#[test]
fn leechable_caps_the_whole_hit_before_taking_the_share() {
    let hit = TypeHit {
        min: 30_000.0,
        max: 70_000.0,
        average: 50_000.0,
    };
    let got = LeechRange::leechable(40_000.0, 100_000.0, hit).unwrap();
    assert_eq!(got.average, 40_000.0 * 0.5);
    assert_eq!(bits(got.min), bits(40_000.0 * (30_000.0 / 80_000.0)));
    assert_eq!(bits(got.max), bits(40_000.0 * (70_000.0 / 120_000.0)));
}

#[test]
fn leechable_is_none_without_damage_and_min_zero_when_the_assumed_minimum_is_not_positive() {
    let none = TypeHit {
        min: 0.0,
        max: 0.0,
        average: 0.0,
    };
    assert_eq!(LeechRange::leechable(40_000.0, 10.0, none), None);
    let wide = TypeHit {
        min: 0.0,
        max: 20.0,
        average: 10.0,
    };
    let got = LeechRange::leechable(40_000.0, 10.0, wide).unwrap();
    assert_eq!(got.min, 0.0);
    assert_eq!(got.average, 10.0);
}

#[test]
fn add_accumulates_each_bound_scaled_by_the_fraction() {
    let mut amounts = LeechRange::default();
    let leechable = LeechRange {
        average: 20.0,
        min: 10.0,
        max: 30.0,
    };
    amounts.add(leechable, 0.05);
    amounts.add(leechable, 0.1);
    assert_eq!(bits(amounts.average), bits(20.0 * 0.05 + 20.0 * 0.1));
    assert_eq!(bits(amounts.min), bits(10.0 * 0.05 + 10.0 * 0.1));
    assert_eq!(bits(amounts.max), bits(30.0 * 0.05 + 30.0 * 0.1));
}

#[test]
fn instant_proportion_clamps_the_sum_to_a_whole_hit() {
    assert_eq!(instant_proportion(-10.0), 0.0);
    assert_eq!(instant_proportion(30.0), 0.3);
    assert_eq!(instant_proportion(250.0), 1.0);
}

#[test]
fn duration_divides_the_base_by_the_rate_held_at_one_percent() {
    assert_eq!(duration(1.0, 2.0), 0.5);
    assert_eq!(bits(duration(1.0, 1.3)), bits(1.0 * (1.0 / 1.3)));
    assert_eq!(duration(1.0, 0.0), 100.0);
    assert_eq!(duration(1.0, -1.0), 100.0);
}

#[test]
fn average_amount_weights_crit_then_non_crit() {
    let want = 0.25 * 8.0 + (1.0 - 0.25) * 3.0;
    assert_eq!(bits(average_amount(0.25, 8.0, 3.0)), bits(want));
}

fn hand(hit: LeechRange, crit: LeechRange, crit_chance: f64, instances: f64) -> HandLeech {
    HandLeech {
        hit,
        crit,
        crit_chance,
        duration: 1.0,
        instances,
    }
}

#[test]
fn a_hand_without_duration_or_instances_has_no_effective_instance() {
    let mut leech = hand(range(1.0, 3.0), range(2.0, 6.0), 10.0, 2.0);
    leech.duration = 0.0;
    assert_eq!(leech.effective(), EffectiveLeech::default());
    let leech = hand(range(1.0, 3.0), range(2.0, 6.0), 10.0, 0.0);
    assert_eq!(leech.effective(), EffectiveLeech::default());
    let leech = hand(range(0.0, 0.0), range(0.0, 0.0), 10.0, 2.0);
    assert_eq!(leech.effective(), EffectiveLeech::default());
}

#[test]
fn one_non_crit_instance_at_a_time_leeches_its_mean() {
    let leech = hand(range(1.0, 3.0), range(0.0, 0.0), 0.0, 0.5);
    let got = leech.effective();
    assert_eq!(got.amount, 2.0);
    assert_eq!(got.active_instances, 0.5);
    assert_eq!(got.crit_active_chance, 0.0);
}

#[test]
fn overlapping_instances_keep_the_expected_strongest_roll() {
    let leech = hand(range(1.0, 3.0), range(0.0, 0.0), 0.0, 3.0);
    let got = leech.effective();
    assert_eq!(
        bits(got.amount),
        bits(1.0 + (3.0 / (3.0 + 1.0)) * (3.0 - 1.0))
    );
    assert_eq!(got.active_instances, 3.0);
}

#[test]
fn crits_dominate_once_any_overlapping_instance_crits() {
    let leech = hand(range(1.0, 3.0), range(2.0, 6.0), 20.0, 2.5);
    let got = leech.effective();
    let (crits, active) = (2.5 * 0.2, 2.5 * 0.2 + 2.5 * (1.0 - 0.2));
    let crit_active = 1.0 - lua::pow(1.0 - crits / active, lua::max(active, 1.0));
    let crit_roll = (2.0 + 6.0) / 2.0;
    let hit_roll = 1.0 + (active / (active + 1.0)) * (3.0 - 1.0);
    let want = crit_active * crit_roll + (1.0 - crit_active) * hit_roll;
    assert_eq!(bits(got.amount), bits(want));
    assert_eq!(bits(got.active_instances), bits(active));
    assert_eq!(bits(got.crit_active_chance), bits(crit_active));
}

#[test]
fn only_crits_leeching_makes_every_active_instance_a_crit() {
    let leech = hand(range(0.0, 0.0), range(2.0, 6.0), 50.0, 4.0);
    let got = leech.effective();
    assert_eq!(got.active_instances, 2.0);
    assert_eq!(got.crit_active_chance, 1.0);
    assert_eq!(bits(got.amount), bits(2.0 + (2.0 / 3.0) * 4.0));
}

#[test]
fn base_range_picks_crit_non_crit_or_the_widest_of_both() {
    let (hit, crit) = (range(1.0, 3.0), range(2.0, 6.0));
    assert_eq!(hand(hit, crit, 100.0, 1.0).base_range(), (2.0, 6.0));
    assert_eq!(
        hand(range(0.0, 0.0), crit, 5.0, 1.0).base_range(),
        (2.0, 6.0)
    );
    assert_eq!(hand(hit, crit, 0.0, 1.0).base_range(), (1.0, 3.0));
    assert_eq!(hand(hit, crit, 5.0, 1.0).base_range(), (1.0, 6.0));
}

fn side(min: f64, max: f64, instances: f64, average_hit: f64) -> HandSide {
    HandSide {
        leech: hand(range(min, max), range(0.0, 0.0), 0.0, instances),
        average_hit,
        amount_average: (min + max) / 2.0,
    }
}

#[test]
fn a_single_hand_takes_the_stronger_instance_and_the_main_hand_on_a_tie() {
    let (strong, weak) = (side(2.0, 4.0, 0.5, 10.0), side(1.0, 3.0, 0.25, 10.0));
    let got = Wield::Single.combine(&weak, &strong);
    assert_eq!((got.amount, got.active_instances), (3.0, 0.5));
    let got = Wield::Single.combine(&strong, &side(2.0, 4.0, 0.25, 10.0));
    assert_eq!((got.amount, got.active_instances), (3.0, 0.5));
    let got = Wield::Single.combine(&strong, &HandSide::default());
    assert_eq!((got.amount, got.active_instances), (3.0, 0.5));
    assert_eq!(got.amount_average, None);
}

#[test]
fn combined_hits_add_below_the_cap_and_share_it_above() {
    let cap = 100.0;
    let (main, off) = (side(2.0, 4.0, 0.5, 30.0), side(1.0, 3.0, 0.25, 40.0));
    let got = Wield::Combined { cap }.combine(&main, &off);
    assert_eq!((got.amount, got.active_instances), (5.0, 0.5));
    assert_eq!(got.amount_average, None);
    let (main, off) = (side(2.0, 4.0, 0.5, 80.0), side(1.0, 3.0, 0.25, 120.0));
    let got = Wield::Combined { cap }.combine(&main, &off);
    let (mh_scale, oh_scale, scale) = (80.0 / 80.0, 120.0 / 100.0, 100.0 / 200.0);
    assert_eq!(
        bits(got.amount),
        bits((3.0 * mh_scale + 2.0 * oh_scale) * scale)
    );
    assert_eq!(
        got.amount_average.map(bits),
        Some(bits((3.0 * mh_scale + 2.0 * oh_scale) * scale))
    );
    assert_eq!(got.active_instances, 0.5);
}

#[test]
fn double_hits_take_the_strongest_of_each_hand_and_their_pooled_roll() {
    let (main, off) = (side(2.0, 4.0, 2.0, 10.0), side(1.0, 6.0, 3.0, 10.0));
    let got = Wield::Double.combine(&main, &off);
    let mh = 2.0 + (2.0 / 3.0) * 2.0;
    let oh = 1.0 + (3.0 / 4.0) * 5.0;
    let pooled_instances = 2.0 + 3.0;
    let pooled = 1.5 + (pooled_instances / (pooled_instances + 1.0)) * (5.0 - 1.5);
    assert_eq!(bits(got.amount), bits(lua::max(lua::max(mh, oh), pooled)));
    assert_eq!(got.active_instances, 3.0);
    let got = Wield::Double.combine(&main, &HandSide::default());
    assert_eq!(bits(got.amount), bits(mh));
}

#[test]
fn alternating_hands_share_uptime_apart_and_keep_the_strongest_when_overlapping() {
    let (main, off) = (side(2.0, 4.0, 0.25, 10.0), side(1.0, 3.0, 0.5, 10.0));
    let got = Wield::Alternating.combine(&main, &off);
    assert_eq!(got.active_instances, 0.75);
    assert_eq!(bits(got.amount), bits((3.0 * 0.25 + 2.0 * 0.5) / 0.75));
    let (main, off) = (side(2.0, 4.0, 0.75, 10.0), side(1.0, 3.0, 0.5, 10.0));
    let got = Wield::Alternating.combine(&main, &off);
    assert_eq!((got.amount, got.active_instances), (3.0, 1.25));
}

#[test]
fn resistance_multiplier_reads_hundredths_of_a_percent_and_stops_at_zero() {
    assert_eq!(resistance_multiplier(0.0), 1.0);
    assert_eq!(
        bits(resistance_multiplier(9861.0)),
        bits((100.0 - 9861.0 / 100.0) / 100.0)
    );
    assert_eq!(resistance_multiplier(20_000.0), 0.0);
}

fn inputs() -> RecoveryInputs {
    RecoveryInputs {
        amount_average: 12.0,
        effective: 9.0,
        active_instances: 0.4,
        duration: 0.8,
        instant: 0.3,
        amount_mod: 1.5,
        resistance: 0.9,
        recovery_rate: 1.2,
        hit_rate: 2.5,
    }
}

#[test]
fn recovery_splits_each_hit_into_instant_and_over_time_leech() {
    let got = Recovery::new(&inputs());
    let per_hit = 12.0 * 1.5 * 0.9;
    let instant = per_hit * 0.3;
    let over_time = 9.0 * 1.5 * 0.9 * (1.0 - 0.3);
    let rate = (over_time / 0.8) * 1.2 * 0.4;
    assert_eq!(bits(got.amount_instant), bits(instant));
    assert_eq!(bits(got.rate_instant), bits(instant * 2.5));
    assert_eq!(bits(got.rate_over_time), bits(rate));
    assert_eq!(bits(got.amount_total), bits(over_time + instant));
    assert_eq!(bits(got.rate_total), bits(instant * 2.5 + rate));
    assert_eq!(
        bits(got.amount_per_hit),
        bits(instant + per_hit * (1.0 - 0.3) * 1.2)
    );
}

#[test]
fn recovery_over_time_needs_a_duration_and_counts_one_active_instance_at_most() {
    let mut no_duration = inputs();
    no_duration.duration = 0.0;
    let got = Recovery::new(&no_duration);
    assert_eq!(got.rate_over_time, 0.0);
    assert_eq!(got.rate_total, got.rate_instant);
    let mut overlapping = inputs();
    overlapping.active_instances = 3.0;
    let got = Recovery::new(&overlapping);
    let over_time = 9.0 * 1.5 * 0.9 * (1.0 - 0.3);
    assert_eq!(
        bits(got.rate_over_time),
        bits((over_time / 0.8) * 1.2 * 1.0)
    );
}
