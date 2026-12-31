use super::*;

/// Sums with `cost` as the level's cost of `resource`.
fn costing(resource: Resource, cost: f64) -> CostSums {
    let mut sums = CostSums::default();
    sums.resources[resource].skill_cost = Some(cost);
    sums
}

/// Ball Lightning level 1 (mana cost 9) with `edit` applied, as the `port-skills-*-sorceress-l50`
/// cost fixtures build it.
fn ball_lightning(edit: impl FnOnce(&mut CostSums)) -> ResourceMap<Cost> {
    let mut sums = costing(Resource::Mana, 9.0);
    edit(&mut sums);
    costs(&sums, None)
}

fn bits(value: Option<f64>) -> Option<u64> {
    value.map(f64::to_bits)
}

#[test]
fn no_cost_writes_every_resource_without_a_cost_and_a_raw_mana_cost_of_zero() {
    let costs = costs(&CostSums::default(), None);
    for (resource, cost) in costs.iter() {
        let raw = (resource == Resource::Mana).then_some(0.0);
        let want = Cost {
            has_cost: false,
            cost: 0.0,
            raw,
        };
        assert_eq!(*cost, want, "{resource:?}");
    }
}

#[test]
fn support_multiplier_and_efficiency_give_the_contagion_golden() {
    // port-skills-contagion-cost-efficiency-witch-l50: Contagion level 6 (mana 17), Magnified
    // Area I (30% more), 36% increased mana cost efficiency.
    let mut sums = costing(Resource::Mana, 17.0);
    sums.support_more = 1.3;
    // calcLib.mod of 36% increased: 1 + 36 / 100, which is 1.3599999999999999.
    sums.resources[Resource::Mana].efficiency = 1.0 + 36.0 / 100.0;
    let mana = costs(&sums, None)[Resource::Mana];
    assert_eq!((mana.has_cost, mana.cost), (true, 16.0));
    assert_eq!(bits(mana.raw), Some(16.250_000_000_000_004_f64.to_bits()));
}

#[test]
fn efficiency_rounds_after_the_floored_increase_as_the_efficiency_goldens() {
    // port-skills-cost-efficiency-stacked-sorceress-l50: 25% and 25% increased efficiency.
    let stacked = ball_lightning(|sums| sums.resources[Resource::Mana].efficiency = 1.5);
    assert_eq!(stacked[Resource::Mana].cost, 6.0);
    assert_eq!(stacked[Resource::Mana].raw, Some(6.0));
    // port-skills-cost-efficiency-increased-cost-sorceress-l50: 50% increased mana cost and
    // efficiency: floor(13.5) = 13, round(13 / 1.5) = 9.
    let increased = ball_lightning(|sums| {
        let mana = &mut sums.resources[Resource::Mana];
        mana.inc = 50.0;
        mana.efficiency = 1.5;
    });
    assert_eq!(increased[Resource::Mana].cost, 9.0);
    assert_eq!(increased[Resource::Mana].raw, Some(9.0));
}

/// 15% or 100% of mana costs converted to life, with flat mana cost `total`.
fn hybrid(share: f64, total: f64) -> ResourceMap<Cost> {
    ball_lightning(|sums| {
        sums.hybrid_life = share;
        let mana = &mut sums.resources[Resource::Mana];
        mana.total = total;
        mana.own_total = total;
    })
}

#[test]
fn partial_life_cost_gives_the_partial_life_cost_goldens() {
    // port-skills-partial-life-cost-added-sorceress-l50: 15% converted, +4 mana cost.
    let added = hybrid(0.15, 4.0);
    let life = added[Resource::Life];
    assert_eq!((life.has_cost, life.cost, life.raw), (true, 2.0, None));
    let mana = added[Resource::Mana];
    assert_eq!((mana.has_cost, mana.cost), (true, 11.0));
    assert_eq!(bits(mana.raw), Some(11.049_999_999_999_999_f64.to_bits()));
    // port-skills-partial-life-cost-reduced-sorceress-l50: -7 mana cost, which converts nothing.
    let reduced = hybrid(0.15, -7.0);
    assert_eq!(reduced[Resource::Life].cost, 1.0);
    assert_eq!(reduced[Resource::Mana].cost, 1.0);
    assert_eq!(bits(reduced[Resource::Mana].raw), Some(1.7_f64.to_bits()));
}

#[test]
fn full_life_cost_gives_the_full_life_cost_goldens() {
    // port-skills-full-life-cost-added-sorceress-l50 and -reduced-.
    for (total, life) in [(4.0, 13.0), (-7.0, 9.0)] {
        let costs = hybrid(1.0, total);
        assert_eq!(costs[Resource::Life].cost, life, "{total}");
        let mana = costs[Resource::Mana];
        assert_eq!((mana.has_cost, mana.cost, mana.raw), (true, 0.0, Some(0.0)));
    }
}

#[test]
fn life_instead_of_mana_gives_the_life_instead_of_mana_golden() {
    // port-skills-life-instead-of-mana-added-sorceress-l50: +4 mana cost.
    let costs = ball_lightning(|sums| {
        sums.life_instead_of_mana = true;
        let mana = &mut sums.resources[Resource::Mana];
        mana.total = 4.0;
        mana.own_total = 4.0;
    });
    let life = costs[Resource::Life];
    assert_eq!((life.has_cost, life.cost), (true, 13.0));
    let mana = costs[Resource::Mana];
    assert_eq!(
        (mana.has_cost, mana.cost, mana.raw),
        (false, 0.0, Some(0.0))
    );
    // The move leaves every mana resource with a raw cost of 0, as the golden writes.
    for resource in [
        Resource::ManaPercent,
        Resource::ManaPerMinute,
        Resource::ManaPercentPerMinute,
    ] {
        assert_eq!(costs[resource].raw, Some(0.0), "{resource:?}");
    }
    assert_eq!(costs[Resource::LifePercent].raw, None);
}

#[test]
fn each_multiplier_rounds_down_unless_it_reduces_the_cost() {
    let mut sums = costing(Resource::Mana, 13.0);
    sums.more_cost = 1.2;
    let mana = &mut sums.resources[Resource::Mana];
    mana.inc = 10.0;
    mana.more = 0.9;
    mana.efficiency = 1.4;
    mana.total = 2.0;
    let cost = costs(&sums, None)[Resource::Mana];
    // floor(1.1 * 13) = 14, ceil(0.9 * 14) = 13, floor(1.2 * 13) = 15, round(15 / 1.4) = 11.
    assert_eq!(cost.cost, 13.0);
    let raw: f64 = 1.1 * 13.0 * 0.9 * 1.2 / 1.4 + 2.0;
    assert_eq!(bits(cost.raw), Some(raw.to_bits()));
    sums.resources[Resource::Mana].inc = -15.0;
    sums.resources[Resource::Mana].more = 1.0;
    sums.more_cost = 1.0;
    sums.resources[Resource::Mana].efficiency = 1.0;
    assert_eq!(
        costs(&sums, None)[Resource::Mana].cost,
        14.0,
        "ceil(11.05) + 2"
    );
}

#[test]
fn a_cost_never_goes_below_zero() {
    let mut sums = costing(Resource::Mana, 13.0);
    sums.resources[Resource::Mana].inc = -150.0;
    sums.resources[Resource::Mana].total = -4.0;
    let cost = costs(&sums, None)[Resource::Mana];
    assert_eq!((cost.has_cost, cost.cost, cost.raw), (true, 0.0, Some(0.0)));
}

#[test]
fn support_multiplier_is_floored_to_four_decimals() {
    let mut sums = costing(Resource::Mana, 10.0);
    sums.support_more = 1.234_56;
    let cost = costs(&sums, None)[Resource::Mana];
    assert_eq!(cost.cost, 12.0);
    assert_eq!(bits(cost.raw), Some((10.0 * 1.2345_f64).to_bits()));
}

#[test]
fn per_minute_cost_is_per_second_to_two_decimals_and_not_rounded_after_efficiency() {
    let mut sums = costing(Resource::ManaPerMinute, 455.0);
    sums.resources[Resource::ManaPerMinute].efficiency = 1.5;
    let cost = costs(&sums, None)[Resource::ManaPerMinute];
    // round(455 / 60, 2) = 7.58, floored to 7.
    assert_eq!(
        (cost.has_cost, cost.cost, cost.raw),
        (true, 7.0 / 1.5, None)
    );
}

#[test]
fn an_upfront_percent_cost_is_not_rounded_after_efficiency() {
    let mut sums = costing(Resource::ManaPercent, 10.0);
    sums.resources[Resource::ManaPercent].efficiency = 1.5;
    assert_eq!(costs(&sums, None)[Resource::ManaPercent].cost, 10.0 / 1.5);
}

#[test]
fn base_mana_cost_as_life_adds_the_floored_scaled_mana_base() {
    let mut sums = costing(Resource::Mana, 15.0);
    sums.support_more = 1.3;
    sums.additional_life = 0.5;
    let costs = costs(&sums, None);
    // round(0 + round(19 * 0) + floor(15 * 1.3) * 0.5) = round(9.5) = 10.
    assert_eq!(costs[Resource::Life].cost, 10.0);
    assert_eq!(costs[Resource::Mana].cost, 19.0, "mana is not reduced");
}

#[test]
fn mana_cost_as_energy_shield_rounds_its_share_of_the_final_mana_base() {
    let mut sums = costing(Resource::Mana, 9.0);
    sums.additional_es = 0.5;
    let costs = costs(&sums, None);
    assert_eq!(costs[Resource::Es].cost, 5.0, "round(4.5)");
    assert_eq!(costs[Resource::Mana].cost, 9.0);
}

#[test]
fn es_instead_of_mana_moves_every_mana_resource_to_its_energy_shield_resource() {
    let costs = ball_lightning(|sums| {
        sums.es_instead_of_mana = true;
        let mana = &mut sums.resources[Resource::Mana];
        mana.total = 4.0;
        mana.own_total = 4.0;
        sums.resources[Resource::ManaPercent].skill_cost = Some(10.0);
        sums.resources[Resource::ManaPerMinute].skill_cost = Some(120.0);
    });
    let es = |resource: Resource| (costs[resource].has_cost, costs[resource].cost);
    assert_eq!(es(Resource::Es), (true, 13.0));
    assert_eq!(es(Resource::EsPercent), (true, 10.0));
    assert_eq!(es(Resource::EsPerMinute), (true, 2.0));
    for resource in [
        Resource::Mana,
        Resource::ManaPercent,
        Resource::ManaPerMinute,
        Resource::ManaPercentPerMinute,
    ] {
        let mana = costs[resource];
        let want = (false, 0.0, Some(0.0));
        assert_eq!((mana.has_cost, mana.cost, mana.raw), want, "{resource:?}");
    }
    assert_eq!(costs[Resource::Life].cost, 0.0);
}

#[test]
fn life_and_es_instead_of_mana_take_each_mana_resource_by_cost_order() {
    let costs = ball_lightning(|sums| {
        sums.life_instead_of_mana = true;
        sums.es_instead_of_mana = true;
        let mana = &mut sums.resources[Resource::Mana];
        mana.total = 4.0;
        mana.own_total = 4.0;
        sums.resources[Resource::ManaPercent].skill_cost = Some(10.0);
    });
    // Life is before ES but after ESPercent, so each takes one of the two mana costs.
    assert_eq!(costs[Resource::Life].cost, 13.0);
    assert_eq!(costs[Resource::EsPercent].cost, 10.0);
    assert!(!costs[Resource::LifePercent].has_cost);
    // Both re-read the flat mana total, so energy shield pays it again and mana goes below 0.
    let es = costs[Resource::Es];
    assert_eq!((es.has_cost, es.cost), (true, 4.0));
    assert_eq!(costs[Resource::Mana].cost, 0.0);
}

#[test]
fn ward_cost_adds_rounded_shares_of_the_mana_and_life_costs() {
    let mut sums = costing(Resource::Mana, 10.0);
    sums.resources[Resource::Life].skill_cost = Some(7.0);
    sums.ward_of_mana = 0.5;
    sums.ward_of_life = 0.3;
    let ward = costs(&sums, None)[Resource::Ward];
    assert_eq!((ward.has_cost, ward.cost), (true, 7.0), "5 + round(2.1)");
}

#[test]
fn rage_instead_of_souls_takes_the_soul_base_and_resets_the_multiplier_after_rage() {
    let mut sums = costing(Resource::Soul, 4.0);
    sums.support_more = 1.5;
    sums.rage_instead_of_souls = true;
    sums.resources[Resource::Mana].skill_cost = Some(10.0);
    sums.resources[Resource::ManaPercent].skill_cost = Some(10.0);
    let costs = costs(&sums, None);
    let soul = costs[Resource::Soul];
    assert_eq!((soul.has_cost, soul.cost), (false, 0.0));
    assert_eq!(
        costs[Resource::Rage].cost,
        4.0,
        "the unmultiplied soul base"
    );
    assert_eq!(costs[Resource::Mana].cost, 15.0, "before rage");
    assert_eq!(costs[Resource::ManaPercent].cost, 10.0, "after rage");
}

#[test]
fn soul_cost_ignores_the_generic_multipliers_and_rounds_once() {
    let mut sums = costing(Resource::Soul, 3.0);
    sums.support_more = 2.0;
    sums.more_cost = 2.0;
    sums.resources[Resource::Soul].inc = 50.0;
    let soul = costs(&sums, None)[Resource::Soul];
    assert_eq!((soul.has_cost, soul.cost), (true, 5.0), "round(1.5 * 3)");
}

#[test]
fn a_reservation_that_becomes_a_cost_adds_to_the_mana_base_with_a_rounding_correction() {
    let sums = CostSums {
        support_more: 1.15,
        ..CostSums::default()
    };
    let reserved = ReservedMana {
        flat: 5.0,
        percent: 2.5,
        mana: 1000.0,
    };
    let mana = costs(&sums, Some(reserved))[Resource::Mana];
    // 5 + floor(25) = 30; round(28.75) - floor(28.75) = 1.
    let raw: f64 = 30.0 * 1.15 + 1.0;
    assert_eq!(bits(mana.raw), Some(raw.to_bits()));
    assert_eq!(mana.cost, floor(raw));
}

#[test]
fn resources_follow_pobs_cost_order_and_life_and_es_take_from_their_mana_resource() {
    let names = Resource::ALL.map(Resource::pob_name);
    let order = [
        "Mana",
        "Life",
        "ES",
        "Ward",
        "Soul",
        "Rage",
        "ManaPercent",
        "ESPercent",
        "LifePercent",
        "WardPercent",
        "ManaPerMinute",
        "ESPerMinute",
        "LifePerMinute",
        "WardPerMinute",
        "ManaPercentPerMinute",
        "ESPercentPerMinute",
        "LifePercentPerMinute",
    ];
    assert_eq!(names, order);
    for resource in Resource::ALL {
        let mana = resource.mana();
        match resource.pool() {
            CostPool::Life | CostPool::Es => {
                assert_eq!(mana.pool(), CostPool::Mana, "{resource:?}");
                let position = |r| Resource::ALL.iter().position(|&at| at == r);
                assert!(position(mana) < position(resource), "{resource:?}");
                assert_eq!(mana.is_upfront(), resource.is_upfront(), "{resource:?}");
                assert_eq!(mana.is_percent(), resource.is_percent(), "{resource:?}");
            }
            _ => assert_eq!(mana, resource),
        }
        assert_eq!(
            resource.is_upfront(),
            !resource.pob_name().ends_with("PerMinute")
        );
        assert_eq!(
            resource.is_percent(),
            resource.pob_name().contains("Percent")
        );
    }
}
