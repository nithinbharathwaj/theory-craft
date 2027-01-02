//! The pool stage on hand-built ModDbs (design note 0004 §6). The slice goldens check it on real
//! builds (`tc-crosscheck`'s `m1_slices` test).

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::num::NonZeroU32;

use tc_core::RequestBudget;
use tc_core::budget::{BudgetLimits, Counter};
use tc_core::canon;
use tc_core::model::{Modifier, VarId};
use tc_engine::perform::{ArmourItems, DEFAULT_MAIN_SKILL, Pools};
use tc_engine::setup::new_state;
use tc_engine::{
    ActorRef, ArmourPiece, ArmourSlot, CalcError, DiagnosticKind, EnvSetup, InvocationId, OutStat,
    PassKind, SkillId, Stage, StageCtx, State,
};

use common::DATA;

const PLAYER: ActorRef = ActorRef::Player;

/// A mod: `name`, `kind` and `value` as canon JSON, and `tags` as `"#1":{…},` entries.
fn modifier(name: &str, kind: &str, value: &str, tags: &str) -> Modifier {
    let json = format!(
        r#"{{{tags}"flags":0,"keywordFlags":0,"name":"{name}","type":"{kind}","value":{value}}}"#
    );
    Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap()
}

fn base(name: &str, value: f64) -> Modifier {
    modifier(name, "BASE", &value.to_string(), "")
}

fn invocation(stage: &Pools<'_>) -> InvocationId {
    InvocationId {
        stage: stage.id(),
        actor: PLAYER,
        skill: None,
        hand: None,
        pass: PassKind::Main,
        occurrence: NonZeroU32::MIN,
    }
}

/// Runs the stage for the player, whose skills are `skills` and mods `mods`, within `budget`.
fn run_in(
    mods: Vec<Modifier>,
    skills: &[&str],
    budget: &mut RequestBudget,
) -> (State, Result<(), CalcError>) {
    let setup = &mut RequestBudget::default();
    let mut state = new_state(&DATA, EnvSetup::MAIN, setup).unwrap();
    for skill in skills {
        state
            .add_skill(PLAYER, SkillId::new(skill).unwrap(), setup)
            .unwrap();
    }
    let stage = Pools::new(&DATA);
    let invocation = invocation(&stage);
    let mut ctx = StageCtx::new(&mut state, setup, &stage, &invocation);
    for modifier in mods {
        ctx.add_mod(PLAYER, modifier).unwrap();
    }
    let mut ctx = StageCtx::new(&mut state, budget, &stage, &invocation);
    let result = stage.run(&mut ctx, &invocation);
    (state, result)
}

fn run(mods: Vec<Modifier>) -> State {
    let (state, result) = run_in(mods, &[DEFAULT_MAIN_SKILL], &mut RequestBudget::default());
    result.unwrap();
    state
}

fn stats<const N: usize>(state: &State, stats: [OutStat; N]) -> [Option<f64>; N] {
    stats.map(|stat| state.stats(PLAYER).unwrap().get(stat))
}

fn flag(state: &State, stat: OutStat) -> Option<bool> {
    state.stats(PLAYER).unwrap().flag(stat)
}

fn condition(state: &State, var: &str) -> bool {
    state.condition(PLAYER, &VarId::from_pob(var)).unwrap()
}

fn unsupported(state: &State) -> Vec<&'static str> {
    let kinds = state
        .diagnostics()
        .iter()
        .map(|diagnostic| &diagnostic.kind);
    kinds
        .map(|kind| match kind {
            DiagnosticKind::Unsupported { mechanic } => *mechanic,
            other => panic!("{other:?}"),
        })
        .collect()
}

#[test]
fn maxima_read_each_pool_mod_and_floor_empty_life_and_mana_at_one_and_spirit_at_zero() {
    let state = run(vec![
        base("Life", 100.0),
        base("ExtraLife", 20.0),
        base("LifeTotal", 7.0),
        base("LifeConvertToArmour", 30.0),
        base("LifeConvertToEvasion", 20.0),
        modifier("Life", "INC", "100", ""),
        base("Mana", 40.0),
        modifier("Mana", "MORE", "50", ""),
    ]);
    let got = stats(
        &state,
        [
            OutStat::Life,
            OutStat::Mana,
            OutStat::Spirit,
            OutStat::LowestOfMaximumLifeAndMaximumMana,
            OutStat::LifeBeforeChaosInoculation,
        ],
    );
    assert_eq!(
        got,
        [147.0, 60.0, 0.0, 60.0, 147.0].map(Some),
        "(100 × 0.5 + 20) × 2 + 7"
    );
    assert_eq!(flag(&state, OutStat::LifeHasOverride), Some(false));
    assert_eq!(flag(&state, OutStat::ChaosInoculation), None);
    let empty = run(vec![base("Life", -5.0), base("Mana", -5.0)]);
    assert_eq!(
        stats(&empty, [OutStat::Life, OutStat::Mana]),
        [Some(1.0), Some(1.0)]
    );
    assert_eq!(
        unsupported(&state),
        ["defence.pool_conversion"],
        "calcs.defence adds LifeTotal again before PoB's last evaluation"
    );
}

#[test]
fn maxima_write_each_pool_before_the_next_reads_it() {
    let per_life = r##""#1":{"type":"PerStat","stat":"Life","div":10},"##;
    let state = run(vec![
        base("Life", 250.0),
        modifier("Mana", "BASE", "1", per_life),
    ]);
    assert_eq!(stats(&state, [OutStat::Mana]), [Some(25.0)]);
}

#[test]
fn maxima_override_replaces_the_arithmetic_and_sets_the_override_flag() {
    let state = run(vec![
        base("Spirit", 100.0),
        modifier("Spirit", "OVERRIDE", "7", ""),
    ]);
    assert_eq!(stats(&state, [OutStat::Spirit]), [Some(7.0)]);
    assert_eq!(flag(&state, OutStat::SpiritHasOverride), Some(true));
}

#[test]
fn maxima_override_that_is_not_a_number_is_an_error() {
    let mods = vec![modifier("Mana", "OVERRIDE", r#""12""#, "")];
    let (_, result) = run_in(mods, &[], &mut RequestBudget::default());
    assert!(
        matches!(
            result,
            Err(CalcError::NotANumber { stage, stat: "Mana" }) if stage == Pools::new(&DATA).id()
        ),
        "{result:?}"
    );
}

#[test]
fn chaos_inoculation_sets_life_to_one_and_full_life() {
    let state = run(vec![
        base("Life", 500.0),
        base("Mana", 80.0),
        modifier("ChaosInoculation", "FLAG", "true", ""),
    ]);
    let got = stats(
        &state,
        [
            OutStat::Life,
            OutStat::LowestOfMaximumLifeAndMaximumMana,
            OutStat::LifeBeforeChaosInoculation,
        ],
    );
    assert_eq!(got, [Some(1.0), Some(1.0), Some(500.0)]);
    assert_eq!(flag(&state, OutStat::ChaosInoculation), Some(true));
    assert!(condition(&state, "FullLife"));
}

#[test]
fn chaos_inoculation_ignores_a_life_override_but_still_flags_it() {
    let state = run(vec![
        base("Life", 500.0),
        modifier("Life", "OVERRIDE", "40", ""),
        modifier("ChaosInoculation", "FLAG", "true", ""),
    ]);
    let got = stats(&state, [OutStat::Life, OutStat::LifeBeforeChaosInoculation]);
    assert_eq!(got, [Some(1.0), Some(500.0)]);
    assert_eq!(flag(&state, OutStat::LifeHasOverride), Some(true));
}

#[test]
fn life_override_without_chaos_inoculation_is_life_before_it() {
    let state = run(vec![
        base("Life", 500.0),
        modifier("Life", "OVERRIDE", "40", ""),
    ]);
    let got = stats(&state, [OutStat::Life, OutStat::LifeBeforeChaosInoculation]);
    assert_eq!(got, [Some(40.0), Some(40.0)]);
}

#[test]
fn reservation_of_chaos_inoculation_life_never_sets_low_life() {
    let inoculated = run(vec![
        base("Life", 500.0),
        base("ExtraLifeReserved", 100.0),
        modifier("ChaosInoculation", "FLAG", "true", ""),
    ]);
    let reserved = stats(
        &inoculated,
        [OutStat::LifeReserved, OutStat::LifeUnreserved],
    );
    assert_eq!(reserved, [Some(1.0), Some(0.0)]);
    assert!(!condition(&inoculated, "LowLife"));
    let one_life = run(vec![base("Life", 1.0), base("ExtraLifeReserved", 100.0)]);
    assert!(
        condition(&one_life, "LowLife"),
        "a life of 1 without the keystone still turns low"
    );
}

#[test]
fn reservation_of_zero_spirit_writes_no_percentages_and_is_not_low() {
    let state = run(vec![]);
    let got = stats(
        &state,
        [
            OutStat::Spirit,
            OutStat::SpiritReserved,
            OutStat::SpiritUnreserved,
            OutStat::SpiritReservedPercent,
            OutStat::SpiritUnreservedPercent,
        ],
    );
    assert_eq!(got, [Some(0.0), Some(0.0), Some(0.0), None, None]);
    assert!(!condition(&state, "LowSpirit"));
}

#[test]
fn life_percentages_default_to_the_low_pool_threshold_and_full_life() {
    let defaults = run(vec![]);
    let set = run(vec![
        base("LowLifePercentage", 0.5),
        base("FullLifePercentage", 0.9),
    ]);
    let percentages = [OutStat::LowLifePercentage, OutStat::FullLifePercentage];
    assert_eq!(stats(&defaults, percentages), [Some(35.0), Some(100.0)]);
    assert_eq!(stats(&set, percentages), [Some(50.0), Some(90.0)]);
}

#[test]
fn reservation_extra_reserved_reserves_only_life_and_lowers_each_cancellable_share() {
    let state = run(vec![
        base("Life", 101.0),
        base("Mana", 50.0),
        base("ExtraLifeReserved", 40.0),
        base("ExtraManaReserved", 10.0),
    ]);
    let life = stats(
        &state,
        [
            OutStat::LifeReserved,
            OutStat::LifeUnreserved,
            OutStat::LifeReservedPercent,
            OutStat::LifeUnreservedPercent,
            OutStat::LifeCancellableReservation,
            OutStat::LifeUncancellableReservation,
        ],
    );
    let unreserved_percent = (101.0 - 41.0) / 101.0 * 100.0;
    let reserved_percent = 41.0 / 101.0 * 100.0;
    assert_eq!(
        life,
        [41.0, 60.0, reserved_percent, unreserved_percent, 60.0, 0.0].map(Some),
        "ceil(101 × 40 / 100)"
    );
    let mana = stats(
        &state,
        [
            OutStat::ManaReserved,
            OutStat::ManaUnreserved,
            OutStat::ManaCancellableReservation,
        ],
    );
    assert_eq!(mana, [0.0, 50.0, 90.0].map(Some));
}

#[test]
fn reservation_sets_low_life_when_the_unreserved_share_reaches_the_low_percentage() {
    let cases = [
        (
            "35% unreserved is low at the default threshold",
            65.0,
            None,
            true,
        ),
        ("36% unreserved is not low", 64.0, None, false),
        (
            "a low percentage above 0 replaces the default",
            60.0,
            Some(0.4),
            true,
        ),
    ];
    for (name, reserved, low_percentage, low) in cases {
        let mut mods = vec![base("Life", 100.0), base("ExtraLifeReserved", reserved)];
        mods.extend(low_percentage.map(|value| base("LowLifePercentage", value)));
        let state = run(mods);
        assert_eq!(condition(&state, "LowLife"), low, "{name}");
        assert!(!condition(&state, "LowMana"), "{name}");
    }
}

#[test]
fn reservation_granted_as_aura_is_reported_unsupported() {
    let aura = r#"{"mod":{"flags":0,"keywordFlags":0,"name":"Armour","type":"BASE","value":1}}"#;
    let state = run(vec![modifier("GrantReservedManaAsAura", "LIST", aura, "")]);
    assert_eq!(unsupported(&state), ["defence.reserved_pool_aura"]);
}

#[test]
fn skill_other_than_the_default_attack_is_reported_as_unsupported_reservation() {
    let skills = [DEFAULT_MAIN_SKILL, "Clarity"];
    let (state, result) = run_in(vec![], &skills, &mut RequestBudget::default());
    result.unwrap();
    assert_eq!(unsupported(&state), ["defence.skill_reservation"]);
}

#[test]
fn skill_scan_is_charged_before_any_pool_is_written() {
    let limit = BudgetLimits::default().with(Counter::Iterations, 1);
    let skills = [DEFAULT_MAIN_SKILL, DEFAULT_MAIN_SKILL];
    let (state, result) = run_in(
        vec![base("Life", 10.0)],
        &skills,
        &mut RequestBudget::new(limit),
    );
    assert!(
        matches!(result, Err(CalcError::BudgetExceeded(_))),
        "{result:?}"
    );
    assert_eq!(stats(&state, [OutStat::Life]), [None]);
}

/// How many times `state` reports `mechanic` unsupported.
fn reported(state: &State, mechanic: &str) -> usize {
    unsupported(state)
        .iter()
        .filter(|reported| **reported == mechanic)
        .count()
}

/// Runs the stage on two copies of a mod `stat` with `tags` per case, and checks that the stage
/// reports `mechanic` once, or not at all.
fn assert_reads(mechanic: &str, cases: &[(&str, &str, &str, bool)]) {
    for &(name, stat, tags, expected) in cases {
        let state = run(vec![
            modifier(stat, "BASE", "1", tags),
            modifier(stat, "BASE", "1", tags),
        ]);
        let times = usize::from(expected);
        assert_eq!(
            reported(&state, mechanic),
            times,
            "{name}: {:?}",
            unsupported(&state)
        );
    }
}

fn assert_unmodelled_reads(cases: &[(&str, &str, &str, bool)]) {
    assert_reads("perform.charges_misc_buffs", cases);
}

#[test]
fn unmodelled_condition_or_multiplier_read_by_a_pool_mod_is_reported_once() {
    assert_unmodelled_reads(&[
        (
            "condition set by a buff",
            "Life",
            r##""#1":{"type":"Condition","var":"AffectedByArcaneSurge"},"##,
            true,
        ),
        (
            "enemy condition set by a curse",
            "Mana",
            r##""#1":{"type":"ActorCondition","actor":"enemy","var":"AffectedByDespair"},"##,
            true,
        ),
        (
            "multiplier set by a buff",
            "ExtraLifeReserved",
            r##""#1":{"type":"Multiplier","var":"Herald"},"##,
            true,
        ),
        (
            "buff stack multiplier as a threshold",
            "Spirit",
            r##""#1":{"type":"MultiplierThreshold","var":"ArcaneSurgeStack","threshold":1},"##,
            true,
        ),
        (
            "multiplier set by a hex as a limit",
            "Life",
            r##""#1":{"type":"Multiplier","var":"Level","limitVar":"HexDoom"},"##,
            true,
        ),
        (
            "condition in a variable list",
            "Life",
            r##""#1":{"type":"Condition","varList":["Combat","AffectedByArcaneSurge"]},"##,
            true,
        ),
        (
            "multiplier set by a buff as a divisor",
            "Life",
            r##""#1":{"type":"Multiplier","var":"Level","divVar":"Herald"},"##,
            true,
        ),
        (
            "multiplier set by a buff as a threshold variable",
            "Mana",
            r##""#1":{"type":"MultiplierThreshold","var":"Level","thresholdVar":"Herald"},"##,
            true,
        ),
        (
            "multiplier set before the attributes",
            "Mana",
            r##""#1":{"type":"Multiplier","var":"BannerValour"},"##,
            true,
        ),
        (
            "condition set by a flask",
            "Life",
            r##""#1":{"type":"Condition","var":"UsingLifeFlask"},"##,
            true,
        ),
        (
            "condition the attribute stage sets",
            "Life",
            r##""#1":{"type":"Condition","var":"StrHighestAttribute"},"##,
            false,
        ),
        (
            "mod the stage does not read",
            "Armour",
            r##""#1":{"type":"Condition","var":"AffectedByArcaneSurge"},"##,
            false,
        ),
    ]);
}

#[test]
fn modelled_condition_or_multiplier_read_by_a_pool_mod_is_not_reported() {
    assert_unmodelled_reads(&[
        (
            "multiplier the charge stage sets",
            "ExtraLifeReserved",
            r##""#1":{"type":"Multiplier","var":"PowerCharge"},"##,
            false,
        ),
        (
            "condition the misc buff stage sets",
            "Life",
            r##""#1":{"type":"Condition","var":"Fortified"},"##,
            false,
        ),
    ]);
}

#[test]
fn unmodelled_multiplier_read_as_a_limit_tags_limit_is_reported_once() {
    assert_unmodelled_reads(&[
        (
            "multiplier set by a hex as a Limit tag's limit",
            "Life",
            r##""#1":{"type":"Limit","limitVar":"HexDoom"},"##,
            true,
        ),
        (
            "Limit tag with a fixed limit",
            "Life",
            r##""#1":{"type":"Limit","limit":10},"##,
            false,
        ),
    ]);
}

#[test]
fn unmodelled_output_read_by_a_pool_mod_is_reported_once() {
    assert_unmodelled_reads(&[
        (
            "output written by the loot step per stat",
            "Mana",
            r##""#1":{"type":"PerStat","stat":"LootQuantityNormalEnemies","div":1},"##,
            true,
        ),
        (
            "output the charge stage writes per stat",
            "Mana",
            r##""#1":{"type":"PerStat","stat":"PowerCharges","div":1},"##,
            false,
        ),
        (
            "multiplier set by a buff as a per stat divisor",
            "Mana",
            r##""#1":{"type":"PerStat","stat":"Str","divVar":"Herald"},"##,
            true,
        ),
        (
            "multiplier set by a buff as a percentage",
            "Life",
            r##""#1":{"type":"PercentStat","stat":"Str","percentVar":"Herald"},"##,
            true,
        ),
        (
            "multiplier set by a buff as a threshold percentage",
            "Spirit",
            r##""#1":{"type":"StatThreshold","stat":"Str","threshold":1,"thresholdPercentVar":"Herald"},"##,
            true,
        ),
        (
            "output written before the attributes",
            "Spirit",
            r##""#1":{"type":"PerStat","stat":"ActiveTotemLimit"},"##,
            true,
        ),
        (
            "output the attribute stage writes per stat",
            "Mana",
            r##""#1":{"type":"PerStat","stat":"Int","div":1},"##,
            false,
        ),
        (
            "output written by the totem step as a percentage",
            "Life",
            r##""#1":{"type":"PercentStat","stat":"TotemsSummoned","percent":10},"##,
            true,
        ),
        (
            "output the attribute stage writes as a percentage",
            "Life",
            r##""#1":{"type":"PercentStat","stat":"Str","percent":10},"##,
            false,
        ),
        (
            "enemy ailment output as a stat threshold",
            "Spirit",
            r##""#1":{"type":"StatThreshold","stat":"CurrentShock","threshold":1},"##,
            true,
        ),
        (
            "attribute requirement as the threshold stat",
            "Spirit",
            r##""#1":{"type":"StatThreshold","stat":"Str","thresholdStat":"ReqStr"},"##,
            true,
        ),
        (
            "output the attribute stage writes as a stat threshold",
            "Spirit",
            r##""#1":{"type":"StatThreshold","stat":"Str","threshold":1},"##,
            false,
        ),
    ]);
}

#[test]
fn unmodelled_read_in_a_nested_mod_is_reported_once() {
    let nested = |tags: &str| {
        let inner = format!(
            r#"{{{tags}"flags":0,"keywordFlags":0,"name":"Armour","type":"BASE","value":1}}"#
        );
        modifier(
            "GrantReservedManaAsAura",
            "LIST",
            &format!(r#"{{"mod":{inner}}}"#),
            "",
        )
    };
    let affected = nested(r##""#1":{"type":"Condition","var":"AffectedByArcaneSurge"},"##);
    let untagged = nested("");
    let mechanic = "perform.charges_misc_buffs";
    assert_eq!(reported(&run(vec![affected]), mechanic), 1);
    assert_eq!(reported(&run(vec![untagged]), mechanic), 0);
}

#[test]
fn pool_mod_reading_the_stage_own_or_later_results_is_reported_as_feedback() {
    assert_reads(
        "defence.pool_feedback",
        &[
            (
                "condition the stage sets",
                "Life",
                r##""#1":{"type":"Condition","var":"LowLife"},"##,
                true,
            ),
            (
                "condition the stage sets on another pool",
                "Spirit",
                r##""#1":{"type":"Condition","var":"FullLife"},"##,
                true,
            ),
            (
                "maximum of a later pool",
                "Life",
                r##""#1":{"type":"PerStat","stat":"Mana"},"##,
                true,
            ),
            (
                "output of a later stage",
                "ExtraLifeReserved",
                r##""#1":{"type":"PerStat","stat":"Armour"},"##,
                true,
            ),
            (
                "maximum of an earlier pool",
                "Mana",
                r##""#1":{"type":"PerStat","stat":"Life"},"##,
                false,
            ),
            (
                "output of the attribute stage",
                "Life",
                r##""#1":{"type":"PerStat","stat":"Str"},"##,
                false,
            ),
            (
                "output of the charge stage",
                "Life",
                r##""#1":{"type":"PerStat","stat":"PowerChargesMax"},"##,
                false,
            ),
            (
                "condition the stage does not set",
                "Life",
                r##""#1":{"type":"Condition","var":"Combat"},"##,
                false,
            ),
        ],
    );
}

#[test]
fn pool_total_or_conversion_to_a_pool_is_reported_as_readded_by_defence() {
    for (name, reported_name) in [
        ("ManaTotal", true),
        ("EnergyShieldConvertToLife", true),
        ("ArmourGainAsMana", true),
        ("LifeConvertToArmour", false),
        ("SpiritTotal", false),
    ] {
        let state = run(vec![base(name, 10.0)]);
        let times = usize::from(reported_name);
        assert_eq!(reported(&state, "defence.pool_conversion"), times, "{name}");
    }
}

#[test]
fn pool_mod_reading_an_armour_slot_output_gets_its_value_without_feedback() {
    let per_body_es = r##""#1":{"type":"PerStat","stat":"EnergyShieldOnBody Armour","div":10},"##;
    let body = ArmourPiece {
        energy_shield: 50.0,
        ..ArmourPiece::default()
    };
    let pools = Pools::new(&DATA);
    let (state, result) = common::stage::run_armoured_in(
        &[&ArmourItems, &pools],
        vec![
            base("Life", 100.0),
            modifier("Life", "BASE", "2", per_body_es),
            modifier("Spirit", "BASE", "3", per_body_es),
        ],
        &[(ArmourSlot::BodyArmour, body)],
        &mut RequestBudget::default(),
    );
    result.unwrap();
    assert_eq!(
        stats(&state, [OutStat::Life, OutStat::Spirit]),
        [Some(110.0), Some(15.0)],
        "50 energy shield on the body armour gives 5 × 2 life and 5 × 3 spirit"
    );
    assert!(
        !unsupported(&state).contains(&"defence.pool_feedback"),
        "{:?}",
        unsupported(&state)
    );
}

#[test]
fn enemy_modifiers_of_the_enemy_reach_the_player_after_its_pools() {
    let life = r#"{"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":100}"#;
    let json = format!(
        r#"{{"flags":0,"keywordFlags":0,"name":"EnemyModifier","source":"Boss","type":"LIST","value":{{"mod":{life}}}}}"#
    );
    let enemy_modifier = Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap();
    let setup = &mut RequestBudget::default();
    let mut state = new_state(&DATA, EnvSetup::MAIN, setup).unwrap();
    let stage = Pools::new(&DATA);
    let invocation = invocation(&stage);
    let mut ctx = StageCtx::new(&mut state, setup, &stage, &invocation);
    ctx.add_mod(PLAYER, base("Life", 50.0)).unwrap();
    ctx.add_mod(ActorRef::Enemy, enemy_modifier).unwrap();
    stage.run(&mut ctx, &invocation).unwrap();
    assert_eq!(stats(&state, [OutStat::Life]), [Some(50.0)]);
    let snapshot = canon::encode(&state.mods_snapshot(PLAYER).unwrap());
    let added =
        r#"{"flags":0,"keywordFlags":0,"name":"Life","source":"Boss","type":"BASE","value":100}"#;
    assert!(snapshot.contains(added), "{snapshot}");
}
