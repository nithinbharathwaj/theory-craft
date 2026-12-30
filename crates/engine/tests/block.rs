//! The block and armour-item stages on hand-built ModDbs. The slice goldens check them on real
//! builds (`tc-crosscheck`'s `m1_slices` test, slice `M2-31`).

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::num::NonZeroU32;

use tc_core::RequestBudget;
use tc_core::budget::{BudgetLimits, Counter};
use tc_core::model::{Modifier, VarId};
use tc_engine::perform::{ArmourItems, Block};
use tc_engine::setup::new_state;
use tc_engine::{
    ActorRef, ArmourPiece, ArmourSlot, CalcError, EnvSetup, InvocationId, OutStat, PassKind, Stage,
    StageCtx, State,
};

use common::DATA;
use common::stage::{modifier, number, run_armoured_in, run_in, stats, unsupported};

const ATTACK: [OutStat; 5] = [
    OutStat::BlockChanceMax,
    OutStat::ShieldBlockChance,
    OutStat::BlockChance,
    OutStat::BlockChanceOverCap,
    OutStat::ProjectileBlockChance,
];

const SPELL: [OutStat; 4] = [
    OutStat::SpellBlockChanceMax,
    OutStat::SpellBlockChance,
    OutStat::SpellBlockChanceOverCap,
    OutStat::SpellProjectileBlockChance,
];

fn flag(name: &str) -> Modifier {
    modifier(name, "FLAG", "true", "")
}

/// The block maxima setup gives every character.
fn maxima() -> Vec<Modifier> {
    vec![
        number("BaseBlockChanceMax", "BASE", 50.0),
        number("BaseSpellBlockChanceMax", "BASE", 50.0),
    ]
}

fn shield(block_chance: f64) -> [(ArmourSlot, ArmourPiece); 1] {
    let piece = ArmourPiece {
        armour: 18.0,
        block_chance: Some(block_chance),
        ..ArmourPiece::default()
    };
    [(ArmourSlot::OffHand, piece)]
}

/// Runs the block stage for the player, whose mods are `mods` after the maxima, wearing
/// `armour`.
fn run(mods: Vec<Modifier>, armour: &[(ArmourSlot, ArmourPiece)]) -> State {
    let mut all = maxima();
    all.extend(mods);
    let stage = Block::new(&DATA);
    let (state, result) = run_armoured_in(&[&stage], all, armour, &mut RequestBudget::default());
    result.unwrap();
    state
}

#[test]
fn block_scales_the_shield_and_added_chance_rounds_and_caps_at_the_maximum() {
    let state = run(
        vec![
            number("BlockChance", "BASE", 5.0),
            number("BlockChance", "INC", 50.0),
            number("BlockChance", "MORE", 10.0),
            number("ProjectileBlockChance", "BASE", 10.0),
        ],
        &shield(26.0),
    );
    assert_eq!(
        stats(&state, ATTACK),
        [Some(50.0), Some(26.0), Some(50.0), Some(1.0), Some(50.0)],
        "(26 + 5) × 1.5 × 1.1 = 51.15 rounds to 51, one over the maximum"
    );
    assert!(unsupported(&state).is_empty());
}

#[test]
fn projectile_block_adds_its_scaled_chance_below_the_maximum() {
    let state = run(
        vec![
            number("BlockChance", "INC", 20.0),
            number("ProjectileBlockChance", "BASE", 5.0),
        ],
        &shield(20.0),
    );
    assert_eq!(
        stats(&state, ATTACK),
        [Some(50.0), Some(20.0), Some(24.0), Some(0.0), Some(30.0)],
        "24 + 5 × 1.2"
    );
}

#[test]
fn block_maximum_takes_its_override_its_cap_or_only_the_base_under_max_resist_rule() {
    let cases = [
        (vec![number("BlockChanceMax", "BASE", 5.0)], 55.0),
        (vec![number("BlockChanceMax", "BASE", 60.0)], 90.0),
        (vec![number("BlockChanceMax", "OVERRIDE", 30.0)], 30.0),
        (
            vec![
                number("BlockChanceMax", "BASE", 5.0),
                flag("MaxBlockChanceModsApplyMaxResist"),
            ],
            50.0,
        ),
    ];
    for (mods, max) in cases {
        let label = format!("{mods:?}");
        let state = run(mods, &shield(26.0));
        assert_eq!(
            stats(&state, [OutStat::BlockChanceMax]),
            [Some(max)],
            "{label}"
        );
    }
}

#[test]
fn block_chance_is_replaced_or_maximal_under_its_flags() {
    let replaced = run(
        vec![number("ReplaceShieldBlock", "OVERRIDE", 40.0)],
        &shield(26.0),
    );
    assert_eq!(
        stats(
            &replaced,
            [OutStat::ShieldBlockChance, OutStat::BlockChance]
        ),
        [Some(26.0), Some(40.0)]
    );
    let maximal = run(vec![flag("MaxBlockIfNotBlockedRecently")], &[]);
    assert_eq!(
        stats(&maximal, [OutStat::ShieldBlockChance, OutStat::BlockChance]),
        [Some(0.0), Some(50.0)]
    );
}

#[test]
fn spell_block_adds_the_scaled_spell_chance_to_the_attack_chance() {
    let state = run(
        vec![
            number("SpellBlockChance", "BASE", 10.0),
            number("BlockChance", "INC", 20.0),
            number("SpellBlockChanceMax", "BASE", 4.0),
            number("ProjectileSpellBlockChance", "BASE", 50.0),
        ],
        &shield(25.0),
    );
    assert_eq!(
        stats(&state, [OutStat::BlockChance]),
        [Some(30.0)],
        "25 × 1.2"
    );
    assert_eq!(
        stats(&state, SPELL),
        [Some(54.0), Some(42.0), Some(0.0), Some(54.0)],
        "30 + 10 × 1.2; the projectile chance is capped at the spell maximum"
    );
}

#[test]
fn spell_block_follows_the_attack_block_or_its_maximum_under_their_flags() {
    let mods = || vec![number("BlockChance", "BASE", 60.0)];
    let mut same = mods();
    same.push(flag("SpellBlockChanceIsBlockChance"));
    let state = run(same, &[]);
    assert_eq!(
        stats(&state, SPELL),
        [Some(50.0), Some(50.0), Some(10.0), Some(50.0)]
    );
    let mut maximal = mods();
    maximal.extend([
        flag("MaxSpellBlockIfNotBlockedRecently"),
        flag("SpellBlockChanceMaxIsBlockChanceMax"),
        number("BlockChanceMax", "BASE", 10.0),
    ]);
    let state = run(maximal, &[]);
    assert_eq!(
        stats(&state, SPELL),
        [Some(60.0), Some(60.0), Some(0.0), Some(60.0)]
    );
}

#[test]
fn cannot_block_flags_zero_their_chances_and_unblockable_enemy_zeroes_both() {
    let mods = || vec![number("BlockChance", "BASE", 20.0)];
    let mut attacks = mods();
    attacks.push(flag("CannotBlockAttacks"));
    let state = run(attacks, &[]);
    assert_eq!(
        stats(
            &state,
            [
                OutStat::BlockChance,
                OutStat::ProjectileBlockChance,
                OutStat::SpellBlockChance,
                OutStat::SpellProjectileBlockChance,
            ]
        ),
        [Some(0.0), Some(0.0), Some(20.0), Some(20.0)]
    );

    let mut state = new_state(&DATA, EnvSetup::MAIN, &mut RequestBudget::default()).unwrap();
    let stage = Block::new(&DATA);
    let invocation = InvocationId {
        stage: stage.id(),
        actor: ActorRef::Player,
        skill: None,
        hand: None,
        pass: PassKind::Main,
        occurrence: NonZeroU32::MIN,
    };
    let budget = &mut RequestBudget::default();
    let mut ctx = StageCtx::new(&mut state, budget, &stage, &invocation);
    for modifier in maxima().into_iter().chain(mods()) {
        ctx.add_mod(ActorRef::Player, modifier).unwrap();
    }
    ctx.add_mod(ActorRef::Enemy, flag("CannotBeBlocked"))
        .unwrap();
    stage.run(&mut ctx, &invocation).unwrap();
    let chances = [OutStat::BlockChance, OutStat::SpellProjectileBlockChance];
    assert_eq!(stats(&state, chances), [Some(0.0), Some(0.0)]);
}

#[test]
fn block_shared_with_an_ally_is_reported() {
    let state = run(vec![flag("BlockAttackChanceIsEqualToPartyMember")], &[]);
    assert_eq!(unsupported(&state), ["defence.ally_block"]);
}

#[test]
fn block_budget_is_charged_before_any_chance_is_written() {
    let stage = Block::new(&DATA);
    let budget = &mut RequestBudget::new(BudgetLimits::default().with(Counter::Iterations, 0));
    let (state, result) = run_in(&[&stage], maxima(), budget);
    assert!(
        matches!(&result, Err(CalcError::BudgetExceeded(e)) if e.counter == Counter::Iterations),
        "{result:?}"
    );
    assert_eq!(stats(&state, [OutStat::BlockChance]), [None]);
}

#[test]
fn armour_items_sum_each_defence_above_zero_and_write_each_slots_with_body_doubling() {
    let pieces = [
        (
            ArmourSlot::Helmet,
            ArmourPiece {
                armour: 29.0,
                energy_shield: 10.0,
                ..ArmourPiece::default()
            },
        ),
        (
            ArmourSlot::BodyArmour,
            ArmourPiece {
                armour: 100.0,
                evasion: -5.0,
                ..ArmourPiece::default()
            },
        ),
    ];
    let mods = vec![flag("DoubleBodyArmourDefence"), flag("Unbreakable")];
    let (state, result) = run_armoured_in(
        &[&ArmourItems],
        mods,
        &pieces,
        &mut RequestBudget::default(),
    );
    result.unwrap();
    assert_eq!(
        stats(
            &state,
            [
                OutStat::ArmourOnAllArmourItems,
                OutStat::EvasionOnAllArmourItems,
                OutStat::EnergyShieldOnAllArmourItems,
                OutStat::WardOnAllArmourItems,
            ]
        ),
        [Some(129.0), None, Some(10.0), None],
        "the totals are the pieces' own values"
    );
    assert_eq!(
        stats(
            &state,
            [
                OutStat::ArmourOnHelmet,
                OutStat::EnergyShieldOnHelmet,
                OutStat::LowestOfArmourAndEvasionOnHelmet,
                OutStat::ArmourOnBodyArmour,
                OutStat::EvasionOnBodyArmour,
                OutStat::LowestOfArmourAndEvasionOnBodyArmour,
                OutStat::ArmourOnGloves,
                OutStat::LowestOfArmourAndEvasionOnGloves,
            ]
        ),
        [
            Some(29.0),
            Some(10.0),
            Some(0.0),
            Some(400.0),
            None,
            Some(-5.0),
            None,
            None
        ],
        "the body armour's armour is doubled twice; its evasion, not above 0, stays raw"
    );
}

#[test]
fn armour_items_lowest_of_a_body_armours_armour_and_evasion_takes_the_doubled_values() {
    let body = ArmourPiece {
        armour: 100.0,
        evasion: 150.0,
        ..ArmourPiece::default()
    };
    let mods = vec![flag("DoubleBodyArmourDefence")];
    let (state, result) = run_armoured_in(
        &[&ArmourItems],
        mods,
        &[(ArmourSlot::BodyArmour, body)],
        &mut RequestBudget::default(),
    );
    result.unwrap();
    assert_eq!(
        stats(
            &state,
            [
                OutStat::ArmourOnBodyArmour,
                OutStat::EvasionOnBodyArmour,
                OutStat::LowestOfArmourAndEvasionOnBodyArmour,
            ]
        ),
        [Some(200.0), Some(300.0), Some(200.0)]
    );
}

/// Runs the block stage for the player, whose mods are `mods` after the maxima, against an enemy
/// with `enemy` mods, in effective mode when `effective` holds.
fn run_against(mods: Vec<Modifier>, enemy: Vec<Modifier>, effective: bool) -> State {
    let mut state = new_state(&DATA, EnvSetup::MAIN, &mut RequestBudget::default()).unwrap();
    let stage = Block::new(&DATA);
    let invocation = InvocationId {
        stage: stage.id(),
        actor: ActorRef::Player,
        skill: None,
        hand: None,
        pass: PassKind::Main,
        occurrence: NonZeroU32::MIN,
    };
    let budget = &mut RequestBudget::default();
    let mut ctx = StageCtx::new(&mut state, budget, &stage, &invocation);
    for modifier in maxima().into_iter().chain(mods) {
        ctx.add_mod(ActorRef::Player, modifier).unwrap();
    }
    for modifier in enemy {
        ctx.add_mod(ActorRef::Enemy, modifier).unwrap();
    }
    ctx.set_condition(ActorRef::Player, VarId::from_pob("Effective"), effective)
        .unwrap();
    stage.run(&mut ctx, &invocation).unwrap();
    state
}

const EFFECTIVE: [OutStat; 5] = [
    OutStat::EffectiveBlockChance,
    OutStat::EffectiveProjectileBlockChance,
    OutStat::EffectiveSpellBlockChance,
    OutStat::EffectiveSpellProjectileBlockChance,
    OutStat::EffectiveAverageBlockChance,
];

/// Block chances of 50 against an enemy reducing them by 25: attack block lucky, projectile
/// block lucky and unlucky, spell block unlucky.
fn effective_case(effective: bool) -> State {
    run_against(
        vec![
            number("BlockChance", "BASE", 60.0),
            flag("BlockChanceIsLucky"),
            flag("ProjectileBlockChanceIsLucky"),
            flag("ProjectileBlockChanceIsUnlucky"),
            flag("SpellBlockChanceIsUnlucky"),
        ],
        vec![number("reduceEnemyBlock", "BASE", 25.0)],
        effective,
    )
}

#[test]
fn effective_block_loses_the_enemy_reduction_and_rolls_its_luck_in_effective_mode() {
    let state = effective_case(true);
    assert_eq!(
        stats(&state, EFFECTIVE),
        [Some(43.75), Some(25.0), Some(6.25), Some(25.0), Some(25.0)],
        "1 − 0.75² lucky, lucky and unlucky cancel, 0.25² unlucky; (43.75 + 25 + 6.25 + 25) / 4"
    );
}

#[test]
fn effective_block_is_the_block_chance_outside_effective_mode() {
    let state = effective_case(false);
    assert_eq!(stats(&state, EFFECTIVE), [Some(50.0); 5]);
}

#[test]
fn effective_block_reduced_below_zero_floors_at_zero() {
    let state = run_against(
        vec![number("BlockChance", "BASE", 20.0)],
        vec![number("reduceEnemyBlock", "BASE", 30.0)],
        true,
    );
    assert_eq!(stats(&state, EFFECTIVE), [Some(0.0); 5]);
}

#[test]
fn block_effect_shows_the_damage_taken_on_block_unless_it_is_zero() {
    let cases = [
        (vec![], Some(100.0), Some(true), Some(0.0)),
        (
            vec![number("BlockEffect", "BASE", 40.0)],
            Some(60.0),
            Some(true),
            Some(40.0),
        ),
        (
            vec![number("BlockEffect", "BASE", 100.0)],
            Some(0.0),
            None,
            None,
        ),
    ];
    for (mods, effect, show, taken) in cases {
        let label = format!("{mods:?}");
        let state = run(mods, &[]);
        let stats = state.stats(ActorRef::Player).unwrap();
        assert_eq!(
            (
                stats.get(OutStat::BlockEffect),
                stats.flag(OutStat::ShowBlockEffect),
                stats.get(OutStat::DamageTakenOnBlock),
            ),
            (effect, show, taken),
            "{label}"
        );
    }
}
